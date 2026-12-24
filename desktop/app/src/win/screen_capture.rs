// SPDX-License-Identifier: GPL-3.0-or-later
//! GPU screen capture via DXGI Desktop Duplication and single-pass BGRA-to-NV12
//! scaling and color conversion via `ID3D11VideoProcessor`.

use std::mem::ManuallyDrop;

use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, POINT, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
                D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
                D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
                D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
                D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Multithread, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoContext1,
                ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
                ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
            },
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
                    DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_MORE_DATA, DXGI_ERROR_NOT_FOUND,
                DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_POINTER_SHAPE_INFO,
                DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR,
                DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME, IDXGIFactory1, IDXGIOutput1,
                IDXGIOutputDuplication, IDXGIResource,
            },
            Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        },
    },
    core::Interface,
};

#[derive(Debug, Clone)]
struct PointerShape {
    shape_type: u32,
    width: u32,
    height: u32,
    pitch: u32,
    data: Vec<u8>,
}

/// Captures a single Windows monitor via DXGI Desktop Duplication into a
/// persistent GPU `ID3D11Texture2D`.
pub struct DxgiScreenCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    adapter_luid: u64,
    duplication: IDXGIOutputDuplication,
    texture: Option<ID3D11Texture2D>,
    texture_desc: Option<(u32, u32, DXGI_FORMAT)>,
    has_frame: bool,
    pointer_shape: Option<PointerShape>,
    pointer_pos: POINT,
    pointer_visible: bool,
    pointer_valid: bool,
    staging: Option<ID3D11Texture2D>,
    staging_desc: Option<(u32, u32, DXGI_FORMAT)>,
    composed: Option<ID3D11Texture2D>,
    composed_desc: Option<(u32, u32, DXGI_FORMAT)>,
    clean_cpu: Option<Vec<u8>>,
    composed_valid: bool,
}

impl std::fmt::Debug for DxgiScreenCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DxgiScreenCapture")
            .field("adapter_luid", &self.adapter_luid)
            .field("texture_desc", &self.texture_desc)
            .field("has_frame", &self.has_frame)
            .finish_non_exhaustive()
    }
}

impl DxgiScreenCapture {
    /// Opens DXGI Desktop Duplication for `target` (matching
    /// `DXGI_OUTPUT_DESC.DesktopCoordinates`) or the primary monitor when `None`.
    pub fn new(target: Option<RECT>) -> windows::core::Result<Self> {
        // SAFETY: DXGI factory/adapter/output enumeration and D3D11 device creation with owned COM interfaces.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let primary_hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut last_error: Option<windows::core::Error> = None;

            for adapter_idx in 0.. {
                let adapter = match factory.EnumAdapters1(adapter_idx) {
                    Ok(adapter) => adapter,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => return Err(e),
                };
                let Ok(adapter_desc) = adapter.GetDesc1() else {
                    continue;
                };
                if adapter_desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let adapter_luid = u64::from(adapter_desc.AdapterLuid.LowPart)
                    | ((adapter_desc.AdapterLuid.HighPart as u64) << 32);

                for output_idx in 0.. {
                    let output = match adapter.EnumOutputs(output_idx) {
                        Ok(output) => output,
                        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                        Err(e) => return Err(e),
                    };
                    let Ok(output_desc) = output.GetDesc() else {
                        continue;
                    };
                    if !output_desc.AttachedToDesktop.as_bool() {
                        continue;
                    }
                    let coords = output_desc.DesktopCoordinates;
                    let matches = match target {
                        Some(r) => {
                            coords.left == r.left
                                && coords.top == r.top
                                && coords.right == r.right
                                && coords.bottom == r.bottom
                        }
                        None => {
                            if !primary_hmon.is_invalid() {
                                output_desc.Monitor == primary_hmon
                            } else {
                                coords.left == 0 && coords.top == 0
                            }
                        }
                    };
                    if !matches {
                        continue;
                    }

                    let mut device: Option<ID3D11Device> = None;
                    let mut context: Option<ID3D11DeviceContext> = None;
                    if let Err(e) = D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        Default::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    ) {
                        last_error = Some(e);
                        continue;
                    }
                    let device = device.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                    let context = context.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                    if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                        let _ = mt.SetMultithreadProtected(true);
                    }

                    let output1: IDXGIOutput1 = output.cast()?;
                    match output1.DuplicateOutput(&device) {
                        Ok(duplication) => {
                            return Ok(Self {
                                device,
                                context,
                                adapter_luid,
                                duplication,
                                texture: None,
                                texture_desc: None,
                                has_frame: false,
                                pointer_shape: None,
                                pointer_pos: POINT::default(),
                                pointer_visible: false,
                                pointer_valid: false,
                                staging: None,
                                staging_desc: None,
                                composed: None,
                                composed_desc: None,
                                clean_cpu: None,
                                composed_valid: false,
                            });
                        }
                        Err(e) => {
                            last_error = Some(e);
                        }
                    }
                }
            }

            Err(last_error.unwrap_or_else(|| windows::core::Error::from(DXGI_ERROR_NOT_FOUND)))
        }
    }

    /// The D3D11 device driving this duplication session.
    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// The DXGI adapter LUID backing `device()`.
    pub fn adapter_luid(&self) -> u64 {
        self.adapter_luid
    }

    fn update_pointer(&mut self, frame_info: &DXGI_OUTDUPL_FRAME_INFO) {
        if frame_info.LastMouseUpdateTime == 0 {
            return;
        }
        self.pointer_valid = true;
        self.pointer_visible = frame_info.PointerPosition.Visible.as_bool();
        self.pointer_pos = frame_info.PointerPosition.Position;
        if frame_info.PointerShapeBufferSize != 0 {
            // The shape must be read before the frame is released; a missing
            // shape only means the last known one keeps being drawn.
            let _ = self.read_pointer_shape(frame_info.PointerShapeBufferSize);
        }
    }

    fn read_pointer_shape(&mut self, size: u32) -> windows::core::Result<()> {
        if size == 0 {
            return Ok(());
        }
        let mut buf = vec![0u8; size as usize];
        let mut needed = 0u32;
        let mut info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        // SAFETY: `buf` is valid for its length; `needed` and `info` are live locals.
        let mut got = unsafe {
            self.duplication.GetFramePointerShape(
                buf.len() as u32,
                buf.as_mut_ptr().cast(),
                &mut needed,
                &mut info,
            )
        };
        let too_small = got.as_ref().err().is_some_and(|e| e.code() == DXGI_ERROR_MORE_DATA);
        if too_small && (1..=1 << 24).contains(&needed) {
            buf.resize(needed as usize, 0);
            // SAFETY: `buf` now holds the size DXGI asked for.
            got = unsafe {
                self.duplication.GetFramePointerShape(
                    buf.len() as u32,
                    buf.as_mut_ptr().cast(),
                    &mut needed,
                    &mut info,
                )
            };
        }
        if got.is_err() || info.Width == 0 || info.Height == 0 || info.Pitch == 0 {
            return Ok(());
        }
        let len = (needed as usize).min(buf.len());
        if len == 0 {
            return Ok(());
        }
        buf.truncate(len);
        self.pointer_shape = Some(PointerShape {
            shape_type: info.Type,
            width: info.Width,
            height: info.Height,
            pitch: info.Pitch,
            data: buf,
        });
        Ok(())
    }

    fn ensure_cursor_resources(
        &mut self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> windows::core::Result<()> {
        let key = (width, height, format);
        if self.staging_desc != Some(key) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging = None;
            // SAFETY: creates a CPU-readable staging texture matching the desktop texture.
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut staging))? };
            self.staging = Some(staging.ok_or_else(|| windows::core::Error::from(E_FAIL))?);
            self.staging_desc = Some(key);
        }
        if self.composed_desc != Some(key) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut composed = None;
            // SAFETY: creates a GPU texture the converter can sample, updated from CPU.
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut composed))? };
            self.composed = Some(composed.ok_or_else(|| windows::core::Error::from(E_FAIL))?);
            self.composed_desc = Some(key);
            self.composed_valid = false;
        }
        Ok(())
    }

    /// Copies the clean desktop texture to CPU so the pointer can be drawn
    /// over it without touching the frame DXGI owns.
    fn readback_clean(&mut self) -> windows::core::Result<()> {
        let Some((width, height, _)) = self.texture_desc else { return Ok(()) };
        let Some(clean) = self.texture.as_ref() else { return Ok(()) };
        let Some(staging) = self.staging.as_ref() else { return Ok(()) };
        // SAFETY: staging and clean have the same size and format and belong to `self.device`.
        unsafe { self.context.CopyResource(staging, clean) };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: `staging` is a STAGING texture mapped for reading and unmapped below.
        unsafe { self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))? };
        let row_bytes = width as usize * 4;
        let mut out = vec![0u8; row_bytes * height as usize];
        let base = mapped.pData.cast::<u8>();
        let pitch = mapped.RowPitch as usize;
        if !base.is_null() && pitch >= row_bytes {
            // SAFETY: each source row is valid for `row_bytes` bytes within the mapped texture.
            unsafe {
                for y in 0..height as usize {
                    let src_row = std::slice::from_raw_parts(base.add(y * pitch), row_bytes);
                    out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src_row);
                }
            }
        }
        // SAFETY: paired with the successful `Map` above.
        unsafe { self.context.Unmap(staging, 0) };
        if base.is_null() || pitch < row_bytes {
            return Err(windows::core::Error::from(E_FAIL));
        }
        self.clean_cpu = Some(out);
        Ok(())
    }

    /// Draws the current pointer over a copy of the clean frame and uploads
    /// it as `composed`, the texture the converter samples while the pointer
    /// is visible.
    fn compose_pointer(&mut self, width: u32, height: u32) -> windows::core::Result<()> {
        let Some(clean) = self.clean_cpu.as_ref() else { return Ok(()) };
        let Some(shape) = self.pointer_shape.as_ref() else { return Ok(()) };
        let Some(composed) = self.composed.as_ref() else { return Ok(()) };
        let mut out = clean.clone();
        draw_pointer(
            &mut out,
            width as usize,
            height as usize,
            shape,
            self.pointer_pos.x,
            self.pointer_pos.y,
        );
        // SAFETY: `out` holds width*height*4 bytes; composed has the same size and format.
        unsafe { self.context.UpdateSubresource(composed, 0, None, out.as_ptr().cast(), width * 4, 0) };
        self.composed_valid = true;
        Ok(())
    }

    /// Copies the desktop frame DXGI presented into our own GPU texture.
    fn copy_presented_frame(&mut self, resource: Option<&IDXGIResource>) -> windows::core::Result<()> {
        let resource = resource.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let src: ID3D11Texture2D = resource.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: valid D3D11 texture interface.
        unsafe { src.GetDesc(&mut desc) };
        let size = (desc.Width, desc.Height, desc.Format);
        if self.texture_desc != Some(size) {
            let tex_desc = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                // The GPU converter's video processor reads it; some drivers
                // (NVIDIA) only take one that's a render target too.
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut dst = None;
            // SAFETY: creates a GPU-only DEFAULT texture matching the acquired frame.
            unsafe { self.device.CreateTexture2D(&tex_desc, None, Some(&mut dst))? };
            self.texture = Some(dst.ok_or_else(|| windows::core::Error::from(E_FAIL))?);
            self.texture_desc = Some(size);
            self.staging = None;
            self.staging_desc = None;
            self.composed = None;
            self.composed_desc = None;
            self.clean_cpu = None;
            self.composed_valid = false;
        }
        let dst = self.texture.as_ref().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        // SAFETY: both textures belong to `self.device` and share dimensions and format.
        unsafe { self.context.CopyResource(dst, &src) };
        self.has_frame = true;
        Ok(())
    }

    /// Picks what the encoder samples this round: the clean frame, or a copy
    /// with the PC's pointer drawn in when the phone asked for it.
    fn displayed_texture(
        &mut self,
        cursor: bool,
        presented: bool,
        pointer_updated: bool,
    ) -> windows::core::Result<Option<&ID3D11Texture2D>> {
        let Some((width, height, format)) = self.texture_desc else {
            return Ok(None);
        };
        let cursor_format = format == DXGI_FORMAT_B8G8R8A8_UNORM || format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB;
        if !cursor || !cursor_format {
            if presented {
                self.clean_cpu = None;
            }
            self.composed_valid = false;
            return Ok(self.texture.as_ref());
        }

        let want_cursor = self.pointer_valid && self.pointer_visible && self.pointer_shape.is_some();
        if presented || want_cursor {
            self.ensure_cursor_resources(width, height, format)?;
        }
        if presented {
            self.readback_clean()?;
            self.composed_valid = false;
        }
        if want_cursor {
            if self.clean_cpu.is_none() {
                self.readback_clean()?;
                self.composed_valid = false;
            }
            if presented || pointer_updated || !self.composed_valid {
                self.compose_pointer(width, height)?;
            }
            if self.composed_valid {
                return Ok(self.composed.as_ref());
            }
        } else {
            self.composed_valid = false;
        }
        Ok(self.texture.as_ref())
    }

    /// Acquires the latest desktop frame non-blockingly (`AcquireNextFrame(0)`),
    /// copies it to a persistent `DEFAULT` GPU texture, and releases the DXGI
    /// frame immediately. Reuses the previous texture on `DXGI_ERROR_WAIT_TIMEOUT`,
    /// and propagates `DXGI_ERROR_ACCESS_LOST` or other fatal errors so the caller
    /// can recreate or fall back. With `cursor`, the pointer is composited
    /// over a copy of the clean frame before it is returned.
    pub fn acquire_texture(&mut self, cursor: bool) -> windows::core::Result<Option<&ID3D11Texture2D>> {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: `AcquireNextFrame` and `ReleaseFrame` are paired whenever `AcquireNextFrame` returns `Ok(())`.
        let acquired = unsafe { self.duplication.AcquireNextFrame(0, &mut frame_info, &mut resource) };
        match acquired {
            Ok(()) => {
                let presented = frame_info.LastPresentTime != 0;
                let pointer_updated = frame_info.LastMouseUpdateTime != 0;
                let copied = (|| -> windows::core::Result<()> {
                    if pointer_updated {
                        self.update_pointer(&frame_info);
                    }
                    if presented {
                        self.copy_presented_frame(resource.as_ref())?;
                    }
                    Ok(())
                })();
                drop(resource);
                // SAFETY: paired with the successful `AcquireNextFrame` above.
                let released = unsafe { self.duplication.ReleaseFrame() };
                copied?;
                released?;

                if !self.has_frame {
                    return Ok(None);
                }
                self.displayed_texture(cursor, presented, pointer_updated)
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                // No new desktop frame, but the pointer may have moved.
                let showing_composed =
                    cursor && self.pointer_valid && self.pointer_visible && self.composed_valid;
                if showing_composed {
                    return Ok(self.composed.as_ref());
                }
                Ok(if self.has_frame { self.texture.as_ref() } else { None })
            }
            Err(e) => Err(e),
        }
    }
}

/// Draws a DXGI pointer shape into a tight BGRA8 frame at `(pos_x, pos_y)`.
fn draw_pointer(dst: &mut [u8], width: usize, height: usize, shape: &PointerShape, pos_x: i32, pos_y: i32) {
    match shape.shape_type {
        t if t == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 as u32 => {
            let pitch = shape.pitch as usize;
            for sy in 0..shape.height as usize {
                let dy = pos_y + sy as i32;
                if dy < 0 || dy >= height as i32 {
                    continue;
                }
                for sx in 0..shape.width as usize {
                    let dx = pos_x + sx as i32;
                    if dx < 0 || dx >= width as i32 {
                        continue;
                    }
                    let off = sy * pitch + sx * 4;
                    if off + 4 > shape.data.len() {
                        continue;
                    }
                    let (sb, sg, sr, sa) =
                        (shape.data[off], shape.data[off + 1], shape.data[off + 2], shape.data[off + 3]);
                    if sa == 0 {
                        continue;
                    }
                    let doff = (dy as usize * width + dx as usize) * 4;
                    let (db, dg, dr) = (dst[doff], dst[doff + 1], dst[doff + 2]);
                    let a = sa as u32;
                    let inv = 255 - a;
                    dst[doff] = ((sb as u32 * a + db as u32 * inv + 127) / 255) as u8;
                    dst[doff + 1] = ((sg as u32 * a + dg as u32 * inv + 127) / 255) as u8;
                    dst[doff + 2] = ((sr as u32 * a + dr as u32 * inv + 127) / 255) as u8;
                    dst[doff + 3] = 0xFF;
                }
            }
        }
        t if t == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32 => {
            let pitch = shape.pitch as usize;
            for sy in 0..shape.height as usize {
                let dy = pos_y + sy as i32;
                if dy < 0 || dy >= height as i32 {
                    continue;
                }
                for sx in 0..shape.width as usize {
                    let dx = pos_x + sx as i32;
                    if dx < 0 || dx >= width as i32 {
                        continue;
                    }
                    let off = sy * pitch + sx * 4;
                    if off + 4 > shape.data.len() {
                        continue;
                    }
                    let (sb, sg, sr, sa) =
                        (shape.data[off], shape.data[off + 1], shape.data[off + 2], shape.data[off + 3]);
                    let doff = (dy as usize * width + dx as usize) * 4;
                    if sa == 0 {
                        dst[doff] = sb;
                        dst[doff + 1] = sg;
                        dst[doff + 2] = sr;
                        dst[doff + 3] = 0xFF;
                    } else if sa == 0xFF {
                        dst[doff] ^= sb;
                        dst[doff + 1] ^= sg;
                        dst[doff + 2] ^= sr;
                    }
                }
            }
        }
        t if t == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 => {
            let half_h = shape.height as usize / 2;
            let pitch = shape.pitch as usize;
            for sy in 0..half_h {
                let dy = pos_y + sy as i32;
                if dy < 0 || dy >= height as i32 {
                    continue;
                }
                let and_row = sy * pitch;
                let xor_row = half_h * pitch + sy * pitch;
                for sx in 0..shape.width as usize {
                    let dx = pos_x + sx as i32;
                    if dx < 0 || dx >= width as i32 {
                        continue;
                    }
                    let byte = sx / 8;
                    let mask = 0x80u8 >> (sx & 7);
                    let and_off = and_row + byte;
                    let xor_off = xor_row + byte;
                    if xor_off >= shape.data.len() || and_off >= shape.data.len() {
                        continue;
                    }
                    let and_bit = shape.data[and_off] & mask != 0;
                    let xor_bit = shape.data[xor_off] & mask != 0;
                    let doff = (dy as usize * width + dx as usize) * 4;
                    let mut px = u32::from_le_bytes([dst[doff], dst[doff + 1], dst[doff + 2], dst[doff + 3]]);
                    let and_mask = if and_bit { 0xFFFF_FFFF } else { 0xFF00_0000 };
                    let xor_mask = if xor_bit { 0x00FF_FFFF } else { 0 };
                    px = (px & and_mask) ^ xor_mask;
                    dst[doff..doff + 4].copy_from_slice(&px.to_le_bytes());
                }
            }
        }
        _ => {}
    }
}

/// Converts, crops, and scales a BGRA8 GPU texture into a persistent NV12
/// `ID3D11Texture2D` in a single `ID3D11VideoProcessor` pass.
pub struct GpuBgraToNv12 {
    device: ID3D11Device,
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    src_size: (u32, u32),
    dst_size: (u32, u32),
    output_texture: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
    cached_input: Option<(ID3D11Texture2D, ID3D11VideoProcessorInputView)>,
}

impl std::fmt::Debug for GpuBgraToNv12 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuBgraToNv12")
            .field("src_size", &self.src_size)
            .field("dst_size", &self.dst_size)
            .finish_non_exhaustive()
    }
}

impl GpuBgraToNv12 {
    /// Creates a video processor and persistent NV12 render-target texture on `device`.
    pub fn new(
        device: &ID3D11Device,
        src_size: (u32, u32),
        dst_size: (u32, u32),
    ) -> windows::core::Result<Self> {
        let (sw, sh) = src_size;
        let (dw, dh) = dst_size;
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 || !dw.is_multiple_of(2) || !dh.is_multiple_of(2) {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        // SAFETY: D3D11 video processor and texture creation on a live `ID3D11Device`.
        unsafe {
            let video: ID3D11VideoDevice = device.cast()?;
            let context: ID3D11VideoContext = device.GetImmediateContext()?.cast()?;
            let enumerator = video.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                InputWidth: sw,
                InputHeight: sh,
                OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                OutputWidth: dw,
                OutputHeight: dh,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            })?;
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;

            let mut output_texture = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: dw,
                    Height: dh,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut output_texture),
            )?;
            let output_texture = output_texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?;

            let mut output_view = None;
            video.CreateVideoProcessorOutputView(
                &output_texture,
                &enumerator,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                },
                Some(&mut output_view),
            )?;
            let output_view = output_view.ok_or_else(|| windows::core::Error::from(E_FAIL))?;

            let full = RECT { left: 0, top: 0, right: dw as i32, bottom: dh as i32 };
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&full));
            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&full));

            if let Ok(colors) = context.cast::<ID3D11VideoContext1>() {
                colors.VideoProcessorSetStreamColorSpace1(
                    &processor,
                    0,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                );
                colors.VideoProcessorSetOutputColorSpace1(
                    &processor,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                );
            } else {
                // Fallback for pre-WDDM 2.0 video contexts: full-range sRGB in, BT.709 studio NV12 out.
                context.VideoProcessorSetStreamColorSpace(
                    &processor,
                    0,
                    &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x24 },
                );
                context.VideoProcessorSetOutputColorSpace(
                    &processor,
                    &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x14 },
                );
            }

            Ok(Self {
                device: device.clone(),
                video,
                context,
                enumerator,
                processor,
                src_size,
                dst_size,
                output_texture,
                output_view,
                cached_input: None,
            })
        }
    }

    /// Returns whether this processor already targets `device`, `src_size`, and `dst_size`.
    pub fn matches(&self, device: &ID3D11Device, src_size: (u32, u32), dst_size: (u32, u32)) -> bool {
        self.device.as_raw() == device.as_raw() && self.src_size == src_size && self.dst_size == dst_size
    }

    /// Crops (`src_rect`), scales, and converts `src` into the persistent NV12 output texture.
    pub fn convert(
        &mut self,
        src: &ID3D11Texture2D,
        src_rect: Option<RECT>,
    ) -> windows::core::Result<&ID3D11Texture2D> {
        let (sw, sh) = self.src_size;
        let source_rect = match src_rect {
            Some(r) => RECT {
                left: r.left.clamp(0, sw as i32),
                top: r.top.clamp(0, sh as i32),
                right: r.right.clamp(0, sw as i32),
                bottom: r.bottom.clamp(0, sh as i32),
            },
            None => RECT { left: 0, top: 0, right: sw as i32, bottom: sh as i32 },
        };
        if source_rect.right <= source_rect.left || source_rect.bottom <= source_rect.top {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }

        // SAFETY: `src` lives on `self.device`; keeping the cloned `ID3D11Texture2D`
        // alongside the cached view ensures the raw pointer cannot be recycled while cached.
        unsafe {
            let need_new_view =
                self.cached_input.as_ref().is_none_or(|(cached, _)| cached.as_raw() != src.as_raw());
            if need_new_view {
                let mut input_view = None;
                self.video.CreateVideoProcessorInputView(
                    src,
                    &self.enumerator,
                    &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                        FourCC: 0,
                        ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 },
                        },
                    },
                    Some(&mut input_view),
                )?;
                let input_view = input_view.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                self.cached_input = Some((src.clone(), input_view));
            }
            let input_view = self
                .cached_input
                .as_ref()
                .map(|(_, v)| v.clone())
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?;

            self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&source_rect));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(input_view)),
                ..Default::default()
            };
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                &self.output_view,
                0,
                std::slice::from_ref(&stream),
            );
            drop(ManuallyDrop::take(&mut stream.pInputSurface));
            result?;
            self.device.GetImmediateContext()?.Flush();
            Ok(&self.output_texture)
        }
    }
}
