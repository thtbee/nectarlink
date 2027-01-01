// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
pub(super) use crate::platform::gamescope_pointer::PointerAt;

#[cfg(target_os = "linux")]
#[derive(Default)]
pub(super) struct WaylandSelection {
    // None until the portal grants access; a grant can have no listable displays.
    pub(super) displays: Option<Vec<nectarlink_core::MirrorDisplay>>,
    pub(super) view_only: bool,
    pub(super) multiple_sources: bool,
    /// Shared for a viewer that uses it as a monitor (`MirrorStart::monitor`):
    /// what its dialog granted is no use for the usual sharing, nor the other way.
    pub(super) monitor: bool,
    pub(super) pending: Option<MirrorStart>,
    pub(super) closing: bool,
}

#[cfg(target_os = "linux")]
impl WaylandSelection {
    pub(super) fn replace_with(&mut self, mut options: MirrorStart) -> Result<(), String> {
        if self.monitor {
            // One screen, with no list to pick from.
            options.display = None;
        } else if let Some(displays) = &self.displays {
            if options.display.is_some_and(|id| !displays.iter().any(|d| d.id == id)) {
                return Err("that monitor isn't shared in this Wayland session".into());
            }
        } else {
            options.display = None;
        }
        self.pending = Some(options);
        Ok(())
    }

    pub(super) fn finish_capture(&mut self, failed: bool) -> Option<MirrorStart> {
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
pub(super) fn wayland_displays(sources: &[ScreenSource]) -> Vec<nectarlink_core::MirrorDisplay> {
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
                number: None,
                name: None,
                is_virtual: None,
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

#[cfg(target_os = "linux")]
pub(crate) fn release_screencast_pointer(peer: &DeviceId) {
    let (portal, output) = {
        let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = active.as_ref().filter(|s| s.peer == *peer) else { return };
        let several = s.wayland.as_ref().is_some_and(|w| w.multiple_sources);
        (s.input_portal.clone().filter(|_| several), s.output_pointer.clone())
    };
    if let Some(portal) = portal {
        portal.reset_screencast_pointer(false);
    }
    if let Some(output) = output {
        output.let_go();
    }
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct SEncParamBase {
    i_usage_type: std::ffi::c_int, // 0 = CAMERA_VIDEO_REAL_TIME
    i_pic_width: std::ffi::c_int,
    i_pic_height: std::ffi::c_int,
    i_target_bitrate: std::ffi::c_int,
    i_rc_mode: std::ffi::c_int, // 1 = RC_BITRATE_MODE
    f_max_frame_rate: f32,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct SSourcePicture {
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
pub(super) struct SLayerBSInfoV20 {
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
pub(super) struct SLayerBSInfo {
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
pub(super) struct SFrameBSInfoV20 {
    i_layer_num: std::ffi::c_int,
    s_layer_info: [SLayerBSInfoV20; 128],
    e_frame_type: std::ffi::c_int, // 1 = IDR, 2 = I, 3 = P, 4 = Skip
    i_frame_size_in_bytes: std::ffi::c_int,
    ui_time_stamp: i64,
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct SFrameBSInfo {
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
pub(super) union FrameBSInfo {
    v20: SFrameBSInfoV20,
    v23: SFrameBSInfo,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct SBitrateInfo {
    i_layer: std::ffi::c_int, // 4 = SPATIAL_LAYER_ALL, 0 = SPATIAL_LAYER_0
    i_bitrate: std::ffi::c_int,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct OpenH264Version {
    u_major: u32,
    u_minor: u32,
    u_revision: u32,
    u_reserved: u32,
}

#[cfg(target_os = "linux")]
pub(super) struct OpenH264EncApi {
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
pub(super) fn openh264_enc_api() -> Option<&'static OpenH264EncApi> {
    static API: std::sync::OnceLock<Option<OpenH264EncApi>> = std::sync::OnceLock::new();
    API.get_or_init(|| unsafe {
        let candidates = [c"libopenh264.so.8", c"libopenh264.so.7", c"libopenh264.so.6", c"libopenh264.so"];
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
    pub(super) encoder: *mut std::ffi::c_void,
    pub(super) width: u32,
    pub(super) height: u32,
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
                i_stride: [w as std::ffi::c_int, (w / 2) as std::ffi::c_int, (w / 2) as std::ffi::c_int, 0],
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
                    let nal_lens =
                        std::slice::from_raw_parts(layer.p_nal_length_in_byte, layer.i_nal_count as usize);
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
                    let nal_lens =
                        std::slice::from_raw_parts(layer.p_nal_length_in_byte, layer.i_nal_count as usize);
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
            return Err("HEVC hardware encoding requires FFmpeg development libraries at build time".into());
        }
        OpenH264Encoder::new(width, height, fps, bitrate).map(Self::OpenH264)
    }

    #[cfg(linux_ffmpeg_video)]
    pub(super) fn next_encoder(
        &mut self,
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> bool {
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

#[cfg(target_os = "linux")]
pub(super) fn new_pc_encoder(
    codec: &str,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
) -> Result<ScreenEncoder, String> {
    ScreenEncoder::new_for_codec(codec, width, height, fps, bitrate)
}

#[cfg(target_os = "linux")]
pub(super) fn capture_shown(_area: Option<()>, dst_w: u32, dst_h: u32, bgra: &mut Vec<u8>) -> bool {
    capture_screen(None, dst_w, dst_h, bgra).is_some()
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct XWindowAttributes {
    pub(super) x: std::ffi::c_int,
    pub(super) y: std::ffi::c_int,
    pub(super) width: std::ffi::c_int,
    pub(super) height: std::ffi::c_int,
    border_width: std::ffi::c_int,
    pub(super) depth: std::ffi::c_int,
    visual: *mut std::ffi::c_void,
    pub(super) root: std::ffi::c_ulong,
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
    pub(super) screen: *mut std::ffi::c_void,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct XImageFuncs {
    create_image: *mut std::ffi::c_void,
    destroy_image: Option<unsafe extern "C" fn(*mut XImage) -> std::ffi::c_int>,
    get_pixel: *mut std::ffi::c_void,
    put_pixel: *mut std::ffi::c_void,
    sub_image: *mut std::ffi::c_void,
    add_pixel: *mut std::ffi::c_void,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(super) struct XImage {
    pub(super) width: std::ffi::c_int,
    pub(super) height: std::ffi::c_int,
    xoffset: std::ffi::c_int,
    pub(super) format: std::ffi::c_int,
    pub(super) data: *mut u8,
    byte_order: std::ffi::c_int,
    bitmap_unit: std::ffi::c_int,
    bitmap_bit_order: std::ffi::c_int,
    bitmap_pad: std::ffi::c_int,
    pub(super) depth: std::ffi::c_int,
    bytes_per_line: std::ffi::c_int,
    bits_per_pixel: std::ffi::c_int,
    red_mask: std::ffi::c_ulong,
    green_mask: std::ffi::c_ulong,
    blue_mask: std::ffi::c_ulong,
    obdata: *mut std::ffi::c_void,
    f: XImageFuncs,
}

#[cfg(target_os = "linux")]
pub(super) struct X11Api {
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
    pub(super) free: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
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
pub(super) struct XErrorEvent {
    pub(super) kind: std::ffi::c_int,
    pub(super) display: *mut std::ffi::c_void,
    resourceid: std::ffi::c_ulong,
    pub(super) serial: std::ffi::c_ulong,
    error_code: u8,
    request_code: u8,
    minor_code: u8,
}

#[cfg(target_os = "linux")]
pub(super) type XErrorHandler =
    Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut XErrorEvent) -> std::ffi::c_int>;

#[cfg(target_os = "linux")]
pub(super) fn x11_api() -> Option<&'static X11Api> {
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
pub(super) struct ThreadX11Display(*mut std::ffi::c_void);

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
pub(super) fn primary_screen_dimensions() -> (u32, u32) {
    with_x11_display(|api, dpy| unsafe {
        let root = (api.default_root_window)(dpy);
        let mut attrs: XWindowAttributes = std::mem::zeroed();
        if (api.get_window_attributes)(dpy, root, &mut attrs) != 0 && attrs.width > 0 && attrs.height > 0 {
            Some((attrs.width as u32, attrs.height as u32))
        } else {
            None
        }
    })
    .unwrap_or((1920, 1080))
}

/// Where Gamescope's pointer is, and the size of the screen it is on; nothing
/// while Gamescope hides it.
#[cfg(target_os = "linux")]
pub(super) fn gamescope_pointer() -> Option<PointerAt> {
    platform::gamescope_pointer::pointer().filter(|&at| !platform::gamescope_pointer::parked(at))
}

/// The pointer drawn into a picture that comes without one (Gamescope's):
/// shown while it moves, and hidden a while after it stops, as Gamescope
/// hides its own. A pointer that hasn't moved since sharing began stays
/// hidden, so a game played with a controller gets no arrow on top.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(super) struct DrawnPointer {
    pub(super) last: Option<(i32, i32)>,
    pub(super) moved: Option<Instant>,
}

#[cfg(target_os = "linux")]
impl DrawnPointer {
    pub(super) const HIDE_AFTER: Duration = Duration::from_secs(3);

    /// Where to draw the pointer in a `dst`-sized picture, given where it
    /// is on its screen and that screen's size, if it shows at all.
    pub(super) fn place(
        &mut self,
        pointer: Option<((i32, i32), (u32, u32))>,
        (dst_w, dst_h): (u32, u32),
        now: Instant,
    ) -> Option<(i32, i32)> {
        let ((x, y), (screen_w, screen_h)) = pointer?;
        if self.last != Some((x, y)) {
            if self.last.is_some() {
                if self.moved.is_none() {
                    tracing::info!("the pointer moved: drawn into Gamescope's picture");
                }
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

/// How many times its own size the pointer is drawn into Gamescope's picture:
/// about a twenty-fifth of the picture's shorter side. At its own size it can't
/// be made out on a phone, which shows up to 2560 pixels across its width.
#[cfg(target_os = "linux")]
pub(super) fn pointer_scale((dst_w, dst_h): (u32, u32)) -> u32 {
    (dst_w.min(dst_h) / 360).max(1)
}

/// Draws an arrow with its tip at (`cx`, `cy`), `scale` times its size.
#[cfg(target_os = "linux")]
pub(super) fn draw_cursor_pointer(bgra: &mut [u8], dst_w: u32, dst_h: u32, (cx, cy): (i32, i32), scale: u32) {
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
    let scale = scale.max(1) as usize;
    for dy in 0..CURSOR.len() * scale {
        let py = cy + dy as i32;
        if py < 0 || py >= dst_h as i32 {
            continue;
        }
        let row = &CURSOR[dy / scale];
        for dx in 0..row.len() * scale {
            let cell = row[dx / scale];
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
        && platform::run_cmd_timeout("gst-inspect-1.0", &["--exists", "pipewiresrc"], Duration::from_secs(2))
            .is_some_and(|out| out.status.success())
}

/// [`pipewire_capture_installed`], checked once: the capabilities are worked
/// out on a Tokio worker each time a toggle or session changes, and the
/// check runs gst-inspect. A mirror request checks again.
#[cfg(target_os = "linux")]
pub(super) fn pipewire_capture_found() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(pipewire_capture_installed)
}

#[cfg(target_os = "linux")]
pub(crate) fn wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Whether this PC can be asked to make a phone or tablet a monitor of its own: the
/// desktop has to make new screens.
#[cfg(target_os = "linux")]
pub(crate) fn makes_phone_monitors() -> bool {
    wayland_session()
        && (platform::hyprland::session()
            || std::env::var("XDG_CURRENT_DESKTOP")
                .is_ok_and(|desktop| platform::screen_portal::makes_new_screens(&desktop)))
}

/// Whether the screen is shared from PipeWire rather than X11: through the
/// portal on Wayland, or from Gamescope's own node in its session (Steam's
/// Game Mode), where the X11 root is black but for the cursor.
#[cfg(target_os = "linux")]
pub(super) fn pipewire_screen() -> bool {
    wayland_session() || platform::gamescope::screen_source().is_some()
}

#[cfg(target_os = "linux")]
pub(super) type LatestFrame = Arc<Mutex<Option<WaylandFrame>>>;

#[cfg(target_os = "linux")]
pub(super) struct WaylandFrame {
    received: Instant,
    pub(super) pixels: Vec<u8>,
    black_since: Option<Instant>,
}

#[cfg(target_os = "linux")]
const WAYLAND_BLACK_TIMEOUT: Duration = Duration::from_secs(3);

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WaylandCaptureMode {
    PipeWire,
    OpenGl,
    RetryPipeWire,
    LastOpenGl,
}

impl WaylandCaptureMode {
    pub(super) fn uses_gl(self) -> bool {
        matches!(self, Self::OpenGl | Self::LastOpenGl)
    }

    pub(super) fn fallback(self) -> Option<Self> {
        match self {
            Self::PipeWire => Some(Self::OpenGl),
            Self::OpenGl => Some(Self::RetryPipeWire),
            Self::RetryPipeWire => Some(Self::LastOpenGl),
            Self::LastOpenGl => None,
        }
    }

    /// What to try next for Gamescope's own screen: the same once more. It
    /// always has the picture in system memory, so OpenGL gets none that this
    /// doesn't. Each change is one more client that leaves, and one that can't
    /// agree on a format ends Gamescope's stream for good
    /// (<https://github.com/OpenGamingCollective/gamescope/issues/27>).
    pub(super) fn gamescope_fallback(self) -> Option<Self> {
        (self == Self::PipeWire).then_some(Self::RetryPipeWire)
    }
}

/// A black desktop can be legitimate. Use this only to trigger one retry,
/// allowing a few non-black samples for the cursor embedded by the portal.
#[cfg(target_os = "linux")]
pub(super) fn wayland_frame_is_nearly_black(pixels: &[u8]) -> bool {
    const SAMPLE_STRIDE: usize = 257;
    let samples = pixels.as_chunks::<4>().0.iter().step_by(SAMPLE_STRIDE);
    let allowed = samples.len() / 100;
    samples.filter(|pixel| pixel[..3].iter().any(|&value| value > 4)).nth(allowed).is_none()
}

#[cfg(target_os = "linux")]
pub(super) struct WaylandScreenCaster {
    pub(super) target: String,
    pub(super) started: Instant,
    child: std::process::Child,
    latest_frame: LatestFrame,
    /// The frame size the pipeline scales to.
    pub(super) size: (u32, u32),
    /// The size a virtual screen is to have, while the desktop is asked for it.
    pub(super) ask_size: Option<(u32, u32)>,
    pub(super) mode: WaylandCaptureMode,
    /// Until the first picture from Gamescope, which sends none of a still screen by itself.
    first_picture: Option<platform::gamescope_pointer::FirstPicture>,
    /// Gamescope's own screen, not a portal's: how its capture ends matters ([`end_pipeline`]).
    gamescope: bool,
}

#[cfg(target_os = "linux")]
impl Drop for WaylandScreenCaster {
    fn drop(&mut self) {
        self.end();
    }
}

/// Has the log's latest lines written to the disk: a PC that hangs loses what
/// only the system's cache has.
#[cfg(target_os = "linux")]
fn write_log_out() {
    if let Some(log) = nectarlink_core::diag::ring::active_files().first()
        && let Ok(file) = std::fs::File::open(log)
    {
        let _ = file.sync_data();
    }
}

/// How long a capture that was asked to end may take before it's killed.
#[cfg(target_os = "linux")]
const ENDS_WITHIN: Duration = Duration::from_millis(1500);

/// How a capture's process ended.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PipelineEnd {
    /// It had ended before.
    Already,
    /// It ended when asked to.
    Asked,
    Killed,
}

/// Ends a gst-launch process: at once, or with `ask` by SIGINT first, the only
/// signal it ends its pipeline for. The pipeline then pauses its PipeWire
/// stream before it leaves.
///
/// Gamescope needs that. When a client that streams just goes away, Gamescope
/// frees the stream's buffers while its other thread still takes one of them,
/// frees it twice, and the whole session crashes
/// (<https://github.com/ValveSoftware/gamescope/issues/2641>). Once the stream
/// is paused, that thread takes none.
#[cfg(target_os = "linux")]
pub(super) fn end_pipeline(child: &mut std::process::Child, ask: bool) -> PipelineEnd {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return PipelineEnd::Already;
    }
    if ask {
        // SAFETY: the process wasn't waited for yet, so its ID is still its own.
        let asked = unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) } == 0;
        let until = Instant::now() + ENDS_WITHIN;
        while asked && Instant::now() < until {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return PipelineEnd::Asked;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    PipelineEnd::Killed
}

impl WaylandScreenCaster {
    /// The fd number the portal's PipeWire connection gets in the capture process.
    const REMOTE_FD: i32 = 3;

    /// Ends the running pipeline.
    fn end(&mut self) {
        if !self.gamescope {
            end_pipeline(&mut self.child, false);
            return;
        }
        // Gamescope or the whole PC has hung or crashed around here: the last
        // of these lines on the disk says how far this got.
        tracing::info!(
            state = ?self.mode,
            pictures = self.latest_at().is_some(),
            secs = self.started.elapsed().as_secs(),
            "ending the capture of Gamescope's screen"
        );
        write_log_out();
        let asked = Instant::now();
        let how = end_pipeline(&mut self.child, true);
        tracing::info!(
            state = ?how,
            elapsed_ms = asked.elapsed().as_millis() as u64,
            "the capture of Gamescope's screen ended"
        );
        write_log_out();
    }

    /// Notes the start of a capture of Gamescope's screen, after it.
    fn note_start(&self) {
        if self.gamescope {
            tracing::info!(
                state = ?self.mode,
                width = self.size.0,
                height = self.size.1,
                asked_for_picture = self.first_picture.is_some(),
                "started a capture of Gamescope's screen"
            );
            write_log_out();
        }
    }

    /// Starts gst-launch reading the portal's stream and writing
    /// raw BGRx frames of `dst_w` x `dst_h` to its stdout.
    fn spawn_pipeline(
        runtime: &tokio::runtime::Runtime,
        portal: &ScreenPortal,
        target: &str,
        (dst_w, dst_h): (u32, u32),
        ask_size: Option<(u32, u32)>,
        mode: WaylandCaptureMode,
    ) -> anyhow::Result<(std::process::Child, LatestFrame)> {
        use std::io::{BufRead, BufReader, Read};
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        let remote = runtime.block_on(portal.open_remote())?;
        let raw = remote.as_raw_fd();
        let mut cmd = Command::new("gst-launch-1.0");
        cmd.args(pipeline_args(target, dst_w, dst_h, ask_size, mode, pipewire_source_property))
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

    pub(super) fn start(
        runtime: &tokio::runtime::Runtime,
        portal: &ScreenPortal,
        target: String,
        size: (u32, u32),
        ask_size: Option<(u32, u32)>,
    ) -> anyhow::Result<Self> {
        let mode = WaylandCaptureMode::PipeWire;
        let gamescope = portal.draws_pointer();
        let first_picture = gamescope.then(platform::gamescope_pointer::FirstPicture::ask).flatten();
        let (child, latest_frame) = Self::spawn_pipeline(runtime, portal, &target, size, ask_size, mode)?;
        let caster = Self {
            target,
            started: Instant::now(),
            child,
            latest_frame,
            size,
            ask_size,
            mode,
            first_picture,
            gamescope,
        };
        caster.note_start();
        Ok(caster)
    }

    pub(super) fn recover(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        portal: &ScreenPortal,
        reason: &str,
    ) -> anyhow::Result<bool> {
        let next = if self.gamescope { self.mode.gamescope_fallback() } else { self.mode.fallback() };
        let next = next.filter(|next| !next.uses_gl() || gl_elements_installed());
        let next = match (next, self.ask_size.take_if(|_| next.is_none())) {
            (Some(next), _) => next,
            // The desktop doesn't make a screen of that size: the one it makes, from the start.
            (None, Some(_)) => WaylandCaptureMode::PipeWire,
            (None, None) => anyhow::bail!("{reason}"),
        };
        tracing::warn!(target = %self.target, from = ?self.mode, to = ?next, reason,
            "switching Wayland screen capture pipeline");
        self.end();
        // Gamescope's picture went to the pipeline that failed, if any came: ask for another.
        self.first_picture = self.gamescope.then(platform::gamescope_pointer::FirstPicture::ask).flatten();
        let (child, latest_frame) =
            Self::spawn_pipeline(runtime, portal, &self.target, self.size, self.ask_size, next)?;
        self.child = child;
        self.latest_frame = latest_frame;
        self.started = Instant::now();
        self.mode = next;
        self.note_start();
        Ok(false)
    }

    /// When the latest picture came, if one did.
    pub(super) fn latest_at(&self) -> Option<Instant> {
        self.latest_frame.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|frame| frame.received)
    }

    pub(super) fn capture(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        portal: &ScreenPortal,
        bgra: &mut Vec<u8>,
    ) -> anyhow::Result<bool> {
        const FRAME_TIMEOUT: Duration = Duration::from_secs(8);
        const TRY_GL_AFTER: Duration = Duration::from_secs(3);
        // Gamescope before 3.17 sends nothing until its screen changes. Two of
        // these are as long as all the other attempts together.
        const GAMESCOPE_FIRST_FRAME: Duration = Duration::from_secs(14);
        let first_frame = if self.gamescope { GAMESCOPE_FIRST_FRAME } else { FRAME_TIMEOUT };
        if let Some(status) = self.child.try_wait()? {
            return self.recover(runtime, portal, &format!("GStreamer capture exited ({status})"));
        }
        let latest = self.latest_frame.lock().unwrap_or_else(|e| e.into_inner());
        let reason = match latest.as_ref() {
            Some(frame) if frame.received.elapsed() >= FRAME_TIMEOUT => "capture stopped supplying frames",
            Some(frame)
                if frame.black_since.is_some_and(|at| frame.received - at >= WAYLAND_BLACK_TIMEOUT) =>
            {
                "OpenGL capture has been nearly black for 3 seconds"
            }
            Some(frame) => {
                bgra.clear();
                bgra.extend_from_slice(&frame.pixels);
                self.first_picture = None;
                return Ok(true);
            }
            None if self.started.elapsed() >= first_frame => "capture supplied no frames",
            None if !self.gamescope && !self.mode.uses_gl() && self.started.elapsed() >= TRY_GL_AFTER => {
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
pub(super) fn pipewire_source_property(name: &str) -> bool {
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
pub(super) fn pipewire_target(source: ScreenSource, has_target_object: bool) -> String {
    if let Some(serial) = source.serial.filter(|_| has_target_object) {
        format!("target-object={serial}")
    } else {
        format!("path={}", source.node_id)
    }
}

#[cfg(target_os = "linux")]
pub(super) fn check_pipewire_target(stream_count: usize, stream_properties: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        stream_count <= 1 || stream_properties,
        "sharing multiple Wayland streams requires pipewiresrc with stream-properties"
    );
    Ok(())
}

/// The size to ask the desktop to make `source` at, for a viewer's monitor
/// of `monitor`: only for a screen it makes, and only where the app says the
/// size. KDE's dialog sets it, and the portal then names it.
#[cfg(target_os = "linux")]
pub(super) fn size_to_ask(source: ScreenSource, monitor: (u32, u32), desktop: &str) -> Option<(u32, u32)> {
    let gnome = desktop.split(':').any(|name| name.eq_ignore_ascii_case("gnome"));
    (source.made && (gnome || source.size.is_none())).then_some(monitor)
}

/// gst-launch arguments: read the selected stream through the portal's
/// PipeWire connection (fd 3) and write raw BGRx frames to stdout. With
/// `ask_size`, only a stream of that size will do, so a desktop that makes
/// the screen for it gives it that size.
#[cfg(target_os = "linux")]
pub(super) fn pipeline_args(
    target: &str,
    dst_w: u32,
    dst_h: u32,
    ask_size: Option<(u32, u32)>,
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
    let asked = ask_size.map(|(w, h)| format!(",width={w},height={h}")).unwrap_or_default();
    if mode.uses_gl() {
        if ask_size.is_some() {
            args.extend(["!".to_owned(), format!("video/x-raw(ANY){asked}")]);
        }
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
        args.extend(["!".to_owned(), format!("video/x-raw{asked}")]);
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
pub(super) fn capture_screen(
    region: Option<crate::platform::browser::RECT>,
    dst_w: u32,
    dst_h: u32,
    bgra: &mut Vec<u8>,
) -> Option<(u32, u32)> {
    with_x11_display(|api, dpy| unsafe {
        let root = (api.default_root_window)(dpy);
        let mut attrs: XWindowAttributes = std::mem::zeroed();
        if (api.get_window_attributes)(dpy, root, &mut attrs) == 0 || attrs.width <= 0 || attrs.height <= 0 {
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
                let sx =
                    ((u64::from(x) * u64::from(src_w)) / u64::from(dst_w)).min(u64::from(src_w - 1)) as usize;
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
            draw_cursor_pointer(bgra, dst_w, dst_h, (cx, cy), 1);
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

#[cfg(target_os = "linux")]
pub(super) fn run_serialized_capture<T>(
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
pub(super) fn run_camera_session(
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
pub(super) fn run_wayland_session(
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
    // Hyprland makes a phone's monitor for the app, not for its portal. Declared before the
    // portal, so it goes once nothing shows it any more.
    let mut own_output = None;
    let mut portal = match platform::gamescope::screen_source() {
        Some(source) => {
            tracing::info!(node = source.node_id, serial = ?source.serial, size = ?source.size,
                "sharing Gamescope's screen");
            if remote_input_allowed(peer) {
                platform::input::prepare_gamescope_input();
            }
            ScreenPortal::gamescope(source)
        }
        None => runtime.block_on(ScreenPortal::open(
            match options.monitor {
                Some(monitor) if crate::pc_viewers::is_pc(&peer) => {
                    Wanted::ExtraMonitor { size: (monitor.width, monitor.height) }
                }
                Some(monitor) if platform::hyprland::session() => {
                    let size = phone_monitor_size(monitor, options.max_size);
                    let own = platform::hyprland_output::OwnOutput::make(size)
                        .ok_or(platform::screen_portal::NoNewScreen)?;
                    Wanted::Output { global: own_output.insert(own).global }
                }
                Some(monitor) => Wanted::PhoneMonitor {
                    size: (monitor.width, monitor.height),
                    input: remote_input_allowed(peer),
                },
                None => Wanted::Monitors { input: remote_input_allowed(peer) },
            },
            &core_host::host().data_dir,
            || stop.load(Ordering::Acquire),
        ))?,
    };
    let result = share_wayland(node, peer, options, stop, force_keyframe, &mut portal);
    // Its thread is about to end, and the monitor below may go only after this.
    let pointer = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)).and_then(|s| s.output_pointer.take())
    };
    drop(pointer);
    runtime.block_on(portal.close());
    drop(own_output);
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
        let (next, pointer) = {
            let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(active) = guard.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) else {
                return Ok(());
            };
            active.video_ready = false;
            active.input_portal = None;
            let pointer = active.output_pointer.take();
            (active.wayland.as_mut().and_then(|s| s.finish_capture(result.is_err())), pointer)
        };
        // A tap that's under way ends on the screen where it began.
        if let Some(pointer) = pointer {
            pointer.retire();
        }
        result?;
        let Some(next) = next else { break };
        if portal.sources.len() == 1 && !portal.view_only {
            crate::remote::release_mirror_touch_for(peer);
        }
        tracing::debug!(peer = %peer.short(), display = ?next.display, "restarting Wayland capture in the same portal session");
        options = next;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn wayland_replacement_pending(stop: &Arc<AtomicBool>) -> bool {
    ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|s| Arc::ptr_eq(&s.stop, stop))
        .and_then(|s| s.wayland.as_ref())
        .is_some_and(|s| s.pending.is_some())
}

/// Whether the system's dialog should stay away: Gamescope has none, and a new screen
/// chosen for a monitor of this size was kept. A desktop that no longer takes that
/// choice asks all the same, once: it's used up then.
#[cfg(target_os = "linux")]
pub(super) fn shares_without_a_dialog(options: &MirrorStart) -> bool {
    platform::gamescope::screen_source().is_some()
        || options.monitor.is_some_and(|monitor| {
            let size = (monitor.width, monitor.height);
            platform::screen_portal::monitor_is_kept(size, &core_host::host().data_dir)
        })
}

/// Tells a viewer that uses this PC's screen as a monitor when the session is
/// locked, or another user's is in front, and when it's back, so nothing of it stays there meanwhile. The
/// lock screen itself is in the picture, but only once the desktop drew it.
#[cfg(target_os = "linux")]
pub(super) struct LockWatch(tokio::task::JoinHandle<()>);

#[cfg(target_os = "linux")]
impl LockWatch {
    /// How often logind is asked. The first time after as long: the viewer has
    /// to have its picture first, which takes back what it knew before.
    const EVERY: Duration = Duration::from_millis(500);
    /// How long one notice may take to go out.
    const NOTICE_TIMEOUT: Duration = Duration::from_secs(2);

    pub(super) fn start(runtime: &tokio::runtime::Runtime, peer: DeviceId) -> LockWatch {
        LockWatch(runtime.spawn(async move {
            let mut told = false;
            loop {
                tokio::time::sleep(Self::EVERY).await;
                // A bus that doesn't answer blocks: not on a worker.
                let away = || platform::session_locked() || platform::session_in_front() == Some(false);
                let Ok(locked) = tokio::task::spawn_blocking(away).await else { return };
                let Some(node) = core_host::node() else { return };
                if locked == told {
                    continue;
                }
                let code = if locked {
                    nectarlink_core::MIRROR_NOTICE_PC_LOCKED
                } else {
                    nectarlink_core::MIRROR_NOTICE_PC_DESKTOP_BACK
                };
                let notice = node.mirror_notice(peer, nectarlink_core::MIRROR_SCREEN, code);
                // One that didn't go out is tried again.
                if matches!(tokio::time::timeout(Self::NOTICE_TIMEOUT, notice).await, Ok(Ok(()))) {
                    told = locked;
                }
            }
        }))
    }
}

#[cfg(target_os = "linux")]
impl Drop for LockWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Why a capture ended early, for the log and the phone's notice.
#[cfg(target_os = "linux")]
pub(super) type CaptureError = anyhow::Error;

/// Whether it ended because there's no screen to be a phone's monitor.
#[cfg(target_os = "linux")]
pub(super) fn has_no_monitor(error: &CaptureError) -> bool {
    error.is::<platform::screen_portal::NoNewScreen>()
}
