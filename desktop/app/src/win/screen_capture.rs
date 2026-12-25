// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! GPU screen capture via DXGI Desktop Duplication and single-pass BGRA-to-NV12
//! scaling and color conversion via `ID3D11VideoProcessor`.

#![allow(unsafe_code)]

use std::{
    cell::Cell,
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, POINT, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_RESOURCE_MISC_GDI_COMPATIBLE, D3D11_SDK_VERSION,
                D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CAPS,
                D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
                D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION, D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT,
                D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
                D3D11_VIDEO_PROCESSOR_ROTATION, D3D11_VIDEO_PROCESSOR_ROTATION_90,
                D3D11_VIDEO_PROCESSOR_ROTATION_180, D3D11_VIDEO_PROCESSOR_ROTATION_270,
                D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY, D3D11_VIDEO_PROCESSOR_STREAM,
                D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
                D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Multithread, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoContext1,
                ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
                ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
            },
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12,
                    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE90,
                    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_RATIONAL,
                    DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
                DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIFactory1, IDXGIOutput1, IDXGIOutput5,
                IDXGIOutputDuplication, IDXGIResource, IDXGISurface1,
            },
            Gdi::{DeleteObject, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        },
        UI::WindowsAndMessaging::{
            CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, HCURSOR, ICONINFO,
        },
    },
    core::Interface,
};

use super::hdr::{ToneMapper, white_nits};

/// Captures a single Windows monitor via DXGI Desktop Duplication into a
/// persistent GPU `ID3D11Texture2D`, with the pointer drawn in.
pub struct DxgiScreenCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    adapter_luid: u64,
    duplication: Option<IDXGIOutputDuplication>,
    hdr: Option<(IDXGIOutput1, ToneMapper)>,
    rotation: D3D11_VIDEO_PROCESSOR_ROTATION,
    /// The upright GPU frame and the last source frame that produced it.
    rotated: Option<(GpuFrameConverter, Option<u64>)>,
    /// The monitor's place on the desktop, in the same pixels as the pointer's.
    area: RECT,
    texture: Option<ID3D11Texture2D>,
    texture_desc: Option<(u32, u32, DXGI_FORMAT)>,
    has_frame: bool,
    /// Counts the frames copied into `texture`, so the pointer is only drawn
    /// again when the picture or the pointer changed.
    frame_serial: u64,
    /// Whether duplication reports the pointer as its own shape on this
    /// monitor, from the last frame that said (None until one has). When the
    /// pointer is drawn into the picture itself (a software pointer) it says
    /// false, and drawing another would show it twice.
    dxgi_pointer_visible: Option<bool>,
    pointer: PointerOverlay,
    /// What the last picture handed out was, and how many different ones
    /// there were so far.
    last_picture: Option<(u64, Option<PointerPlace>)>,
    pictures: u64,
}

/// The pointer's handle and where its image is drawn.
type PointerPlace = (usize, (i32, i32));

/// The latest picture of a monitor.
#[derive(Debug)]
pub struct Captured<'a> {
    pub texture: &'a ID3D11Texture2D,
    /// Another one each time the picture, or the pointer in it, changed.
    pub number: u64,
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
                    let mut hdr = None;
                    let duplication = if let Some(white) = white_nits(&output) {
                        match duplicate_hdr(&output1, &device, white) {
                            Ok((duplication, mapper)) => {
                                hdr = Some((output1, mapper));
                                Ok(duplication)
                            }
                            Err(error) => {
                                tracing::info!(%error, "HDR capture unavailable; using legacy duplication");
                                output1.DuplicateOutput(&device)
                            }
                        }
                    } else {
                        output1.DuplicateOutput(&device)
                    };
                    match duplication {
                        Ok(duplication) => {
                            let rotation = display_rotation(duplication.GetDesc().Rotation);
                            return Ok(Self {
                                device,
                                context,
                                adapter_luid,
                                duplication: Some(duplication),
                                hdr,
                                rotation,
                                rotated: None,
                                area: coords,
                                texture: None,
                                texture_desc: None,
                                has_frame: false,
                                frame_serial: 0,
                                dxgi_pointer_visible: None,
                                pointer: PointerOverlay::default(),
                                last_picture: None,
                                pictures: 0,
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

    /// Acquires the latest desktop frame non-blockingly (`AcquireNextFrame(0)`),
    /// copies it to a persistent `DEFAULT` GPU texture, and releases the DXGI
    /// frame immediately. Reuses the previous texture on `DXGI_ERROR_WAIT_TIMEOUT`,
    /// and propagates `DXGI_ERROR_ACCESS_LOST` or other fatal errors so the caller
    /// can recreate or fall back.
    ///
    /// Desktop duplication leaves the pointer out, so it's drawn on a copy of
    /// the frame while it shows on this monitor (#781). That happens on every
    /// call, a timed out one too: moving only the mouse changes no frame.
    pub fn acquire_texture(&mut self) -> windows::core::Result<Option<Captured<'_>>> {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let duplication = self.duplication.as_ref().ok_or(E_FAIL)?;
        // SAFETY: `AcquireNextFrame` and `ReleaseFrame` are paired whenever `AcquireNextFrame` returns `Ok(())`.
        let acquired = unsafe { duplication.AcquireNextFrame(0, &mut frame_info, &mut resource) };
        match acquired {
            Ok(()) => {
                // Pointer details come only with frames where the mouse changed.
                if frame_info.LastMouseUpdateTime != 0 {
                    self.dxgi_pointer_visible = Some(frame_info.PointerPosition.Visible.as_bool());
                }
                let copy_result = (|| -> windows::core::Result<()> {
                    if frame_info.LastPresentTime == 0 {
                        return Ok(());
                    }
                    let resource = resource.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                    let src: ID3D11Texture2D = resource.cast()?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    // SAFETY: valid D3D11 texture interface.
                    unsafe { src.GetDesc(&mut desc) };
                    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                        && let Some((_, mapper)) = &mut self.hdr
                    {
                        let frame = mapper.convert(&self.device, &self.context, &src, &desc)?;
                        let size = (desc.Width, desc.Height, DXGI_FORMAT_B8G8R8A8_UNORM);
                        if self.texture_desc != Some(size) {
                            self.rotated = None;
                        }
                        self.texture = Some(frame);
                        self.texture_desc = Some(size);
                        self.has_frame = true;
                        self.frame_serial = self.frame_serial.wrapping_add(1);
                        return Ok(());
                    }
                    if self.texture_desc != Some((desc.Width, desc.Height, desc.Format)) {
                        let tex_desc = D3D11_TEXTURE2D_DESC {
                            Width: desc.Width,
                            Height: desc.Height,
                            MipLevels: 1,
                            ArraySize: 1,
                            Format: desc.Format,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            Usage: D3D11_USAGE_DEFAULT,
                            // The GPU converter's video processor reads it; some
                            // drivers (NVIDIA) only take one that's a render target too.
                            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                            CPUAccessFlags: 0,
                            MiscFlags: 0,
                        };
                        let mut dst = None;
                        // SAFETY: creates a GPU-only DEFAULT texture matching the acquired frame.
                        unsafe { self.device.CreateTexture2D(&tex_desc, None, Some(&mut dst))? };
                        self.texture = Some(dst.ok_or_else(|| windows::core::Error::from(E_FAIL))?);
                        self.texture_desc = Some((desc.Width, desc.Height, desc.Format));
                        self.rotated = None;
                    }
                    if let Some(dst) = self.texture.as_ref() {
                        // SAFETY: both textures belong to `self.device` and share dimensions and format.
                        unsafe { self.context.CopyResource(dst, &src) };
                        self.has_frame = true;
                        self.frame_serial = self.frame_serial.wrapping_add(1);
                    }
                    Ok(())
                })();
                // SAFETY: paired with the successful `AcquireNextFrame` above.
                let release_result = unsafe { duplication.ReleaseFrame() };
                if let Err(error) = &copy_result
                    && let Some((output, _)) = self.hdr.take()
                {
                    release_result?;
                    tracing::info!(%error, "HDR frame failed; using legacy duplication");
                    // DXGI permits only one duplication per output in this process.
                    self.duplication = None;
                    // SAFETY: the old frame and duplication are released, same adapter and device.
                    self.duplication = Some(unsafe { output.DuplicateOutput(&self.device)? });
                    return self.acquire_texture();
                }
                copy_result?;
                release_result?;
                self.frame_with_pointer()
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => self.frame_with_pointer(),
            Err(e) => Err(e),
        }
    }

    /// The latest frame, or its copy with the pointer drawn in when the
    /// pointer shows on this monitor.
    fn frame_with_pointer(&mut self) -> windows::core::Result<Option<Captured<'_>>> {
        let (Some(frame), Some((width, height, format))) =
            (self.texture.as_ref().filter(|_| self.has_frame), self.texture_desc)
        else {
            return Ok(None);
        };
        let (frame, desc) = if self.rotation == D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY {
            (frame, (width, height, format))
        } else {
            // DXGI supplies sideways pixels. Make them upright before drawing the cursor
            // in desktop coordinates, and reuse that frame when only the pointer moves.
            let (converter, serial) = match &mut self.rotated {
                Some(rotated) => rotated,
                slot @ None => {
                    let size = if matches!(
                        self.rotation,
                        D3D11_VIDEO_PROCESSOR_ROTATION_90 | D3D11_VIDEO_PROCESSOR_ROTATION_270
                    ) {
                        (height, width)
                    } else {
                        (width, height)
                    };
                    slot.insert((
                        GpuFrameConverter::new(
                            &self.device,
                            (width, height),
                            size,
                            DXGI_FORMAT_B8G8R8A8_UNORM,
                            self.rotation,
                        )?,
                        None,
                    ))
                }
            };
            if *serial != Some(self.frame_serial) {
                converter.convert(frame, None)?;
                *serial = Some(self.frame_serial);
            }
            let (width, height) = converter.dst_size;
            (converter.output(), (width, height, DXGI_FORMAT_B8G8R8A8_UNORM))
        };

        let drawn = should_draw_pointer(self.dxgi_pointer_visible)
            && self.pointer.compose(&self.device, &self.context, frame, desc, self.area, self.frame_serial);
        let place = self.pointer.drawn.filter(|_| drawn).map(|(_, cursor, at)| (cursor, at));
        let picture = Some((self.frame_serial, place));
        if self.last_picture != picture {
            self.last_picture = picture;
            self.pictures = self.pictures.wrapping_add(1);
        }
        let texture = if drawn { self.pointer.texture.as_ref() } else { Some(frame) };
        Ok(texture.map(|texture| Captured { texture, number: self.pictures }))
    }
}

fn duplicate_hdr(
    output: &IDXGIOutput1,
    device: &ID3D11Device,
    white: f32,
) -> windows::core::Result<(IDXGIOutputDuplication, ToneMapper)> {
    let mapper = ToneMapper::new(device, white)?;
    let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
    // SAFETY: the device was created on the adapter owning this output.
    let duplication = unsafe { output.cast::<IDXGIOutput5>()?.DuplicateOutput1(device, 0, &formats)? };
    Ok((duplication, mapper))
}

fn display_rotation(rotation: DXGI_MODE_ROTATION) -> D3D11_VIDEO_PROCESSOR_ROTATION {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => D3D11_VIDEO_PROCESSOR_ROTATION_90,
        DXGI_MODE_ROTATION_ROTATE180 => D3D11_VIDEO_PROCESSOR_ROTATION_180,
        DXGI_MODE_ROTATION_ROTATE270 => D3D11_VIDEO_PROCESSOR_ROTATION_270,
        _ => D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY,
    }
}

/// Whether to draw the pointer, given what duplication last said about it:
/// not when it reported the pointer hidden as a shape, which means it's on
/// another monitor or already in the picture.
fn should_draw_pointer(dxgi_pointer_visible: Option<bool>) -> bool {
    dxgi_pointer_visible != Some(false)
}

/// A GDI-compatible copy of the captured frame that the pointer is drawn on.
/// `DrawIconEx` draws every kind of pointer the way Windows does, inverting
/// ones included, which the raw shapes from `GetFramePointerShape` would need
/// a shader for.
#[derive(Default)]
struct PointerOverlay {
    texture: Option<ID3D11Texture2D>,
    size: (u32, u32),
    /// What `texture` holds now: the frame's serial, the pointer's handle and
    /// where its image was drawn.
    drawn: Option<(u64, usize, (i32, i32))>,
    /// Set once drawing failed, so the plain frame goes out from then on.
    failed: bool,
}

impl PointerOverlay {
    /// Draws the pointer on a copy of `frame` when it shows inside `area`, and
    /// says whether `texture` now holds that copy. Draws only when the frame,
    /// the pointer or its place changed since the last call.
    fn compose(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &ID3D11Texture2D,
        (width, height, format): (u32, u32, DXGI_FORMAT),
        area: RECT,
        frame_serial: u64,
    ) -> bool {
        if self.failed || format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return false;
        }
        let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        // SAFETY: `info` is a writable CURSORINFO with its size set.
        let showing = unsafe { GetCursorInfo(&mut info) }.is_ok()
            && info.flags.0 & CURSOR_SHOWING.0 != 0
            && !info.hCursor.is_invalid();
        if !showing {
            return false;
        }
        let pos = (info.ptScreenPos.x, info.ptScreenPos.y);
        let Some(at) = pointer_in_frame(pos, cursor_hotspot(info.hCursor), area, (width, height)) else {
            return false;
        };
        let state = (frame_serial, info.hCursor.0 as usize, at);
        if self.texture.is_some() && self.size == (width, height) && self.drawn == Some(state) {
            return true;
        }
        match self.draw(device, context, frame, (width, height), info.hCursor, at) {
            Ok(()) => {
                self.drawn = Some(state);
                true
            }
            Err(error) => {
                tracing::info!(%error, "can't draw the pointer on the shared screen");
                self.failed = true;
                self.texture = None;
                self.drawn = None;
                false
            }
        }
    }

    fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &ID3D11Texture2D,
        size: (u32, u32),
        cursor: HCURSOR,
        at: (i32, i32),
    ) -> windows::core::Result<()> {
        if self.texture.is_none() || self.size != size {
            self.texture = None;
            self.drawn = None;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                // Bound like the frame for the video processor. GDI needs a render target.
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32,
            };
            let mut texture = None;
            // SAFETY: creates a GPU-only texture on a live device.
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
            self.texture = Some(texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?);
            self.size = size;
        }
        let texture = self.texture.as_ref().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let surface: IDXGISurface1 = texture.cast()?;
        // SAFETY: both textures live on `device` with the same size and format.
        // The DC is released before D3D uses the texture again.
        unsafe {
            context.CopyResource(texture, frame);
            let hdc = surface.GetDC(false)?;
            // A pointer that changed since GetCursorInfo can fail to draw; the
            // next frame draws the new one, so this one goes out without it.
            let _ = DrawIconEx(hdc, at.0, at.1, cursor.into(), 0, 0, 0, None, DI_NORMAL);
            surface.ReleaseDC(None)
        }
    }
}

/// Where `DrawIconEx` puts the pointer's image, its top-left corner, in a
/// frame of `frame` pixels showing the desktop's `area`. `pos` is the
/// pointer's spot on the desktop and `hotspot` that spot in its image. None
/// when the pointer is on another screen.
pub fn pointer_in_frame(
    pos: (i32, i32),
    hotspot: (i32, i32),
    area: RECT,
    frame: (u32, u32),
) -> Option<(i32, i32)> {
    let width = i64::from(area.right) - i64::from(area.left);
    let height = i64::from(area.bottom) - i64::from(area.top);
    let inside = (area.left..area.right).contains(&pos.0) && (area.top..area.bottom).contains(&pos.1);
    if width <= 0 || height <= 0 || !inside {
        return None;
    }
    let x = (i64::from(pos.0) - i64::from(area.left)) * i64::from(frame.0) / width;
    let y = (i64::from(pos.1) - i64::from(area.top)) * i64::from(frame.1) / height;
    Some((x as i32 - hotspot.0, y as i32 - hotspot.1))
}

/// The spot in `cursor`'s image that points. Remembered for the last pointer
/// asked about, as it rarely changes from one frame to the next.
pub fn cursor_hotspot(cursor: HCURSOR) -> (i32, i32) {
    thread_local! {
        static LAST: Cell<Option<(usize, (i32, i32))>> = const { Cell::new(None) };
    }
    let key = cursor.0 as usize;
    if let Some((last, hotspot)) = LAST.get()
        && last == key
    {
        return hotspot;
    }
    let mut info = ICONINFO::default();
    // SAFETY: `info` is writable, and the bitmaps GetIconInfo makes are deleted here.
    let hotspot = unsafe {
        if GetIconInfo(cursor.into(), &mut info).is_ok() {
            if !info.hbmMask.is_invalid() {
                let _ = DeleteObject(info.hbmMask.into());
            }
            if !info.hbmColor.is_invalid() {
                let _ = DeleteObject(info.hbmColor.into());
            }
            (info.xHotspot as i32, info.yHotspot as i32)
        } else {
            (0, 0)
        }
    };
    LAST.set(Some((key, hotspot)));
    hotspot
}

/// The most frames an encoder may hold at once before frames are skipped.
pub const MAX_POOLED_FRAMES: usize = 8;
/// The fewest textures frames take turns between, even when the encoder
/// lets go of each at once: one may still read a texture after it released
/// the frame's sample, which the pool can't see.
pub const MIN_POOLED_FRAMES: usize = 4;

/// Output frames that an encoder may still read after it took them, so a
/// new frame never goes into one it holds: a slot is busy from when it's
/// handed out until whoever holds it says it's done.
pub struct FramePool<T> {
    /// Each slot, whether it's busy, and which hand-out it last went in.
    slots: Vec<(T, Arc<AtomicBool>, Option<u64>)>,
    min: usize,
    max: usize,
    /// Hand-outs so far.
    handed_out: u64,
}

impl<T> FramePool<T> {
    /// A pool in which a slot goes out again only after at least `min - 1`
    /// others did, while there's room for more (`max`).
    pub fn new(min: usize, max: usize) -> Self {
        let max = max.max(1);
        Self { slots: Vec::new(), min: min.clamp(1, max), max, handed_out: 0 }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Adds a slot without handing it out.
    pub fn push(&mut self, item: T) {
        self.slots.push((item, Arc::new(AtomicBool::new(false)), None));
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.slots.get(index).map(|(item, ..)| item)
    }

    /// Hands out the free slot that went out longest ago (one never used
    /// first), or a new one from `make` when that one went out in the last
    /// `min - 1` hand-outs, or none is free, and there's room. None while
    /// all `max` are busy.
    pub fn acquire<E>(
        &mut self,
        make: impl FnOnce() -> Result<T, E>,
    ) -> Result<Option<(usize, Arc<AtomicBool>)>, E> {
        let oldest = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, (_, busy, _))| !busy.load(Ordering::Acquire))
            .min_by_key(|(index, (_, _, last))| (*last, *index))
            .map(|(index, (_, _, last))| (index, *last));
        let rested = |last: Option<u64>| last.is_none_or(|last| self.handed_out - last >= self.min as u64);
        let index = match oldest {
            Some((index, last)) if rested(last) || self.slots.len() >= self.max => index,
            _ if self.slots.len() < self.max => {
                self.push(make()?);
                self.slots.len() - 1
            }
            _ => return Ok(None),
        };
        let slot = &mut self.slots[index];
        slot.1.store(true, Ordering::Release);
        slot.2 = Some(self.handed_out);
        self.handed_out += 1;
        Ok(Some((index, Arc::clone(&slot.1))))
    }
}

/// A frame from [`GpuFrameConverter::convert_pooled`]. Its texture isn't
/// used again until it's released: when this drops, or, once handed off,
/// when whoever took it says so.
pub struct PooledFrame {
    texture: ID3D11Texture2D,
    busy: Option<Arc<AtomicBool>>,
}

impl PooledFrame {
    pub fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    /// Takes over releasing the texture: store false in the flag returned
    /// once nothing reads it any more.
    pub fn hand_off(&mut self) -> Option<Arc<AtomicBool>> {
        self.busy.take()
    }
}

impl Drop for PooledFrame {
    fn drop(&mut self) {
        if let Some(busy) = self.busy.take() {
            busy.store(false, Ordering::Release);
        }
    }
}

struct OutputSlot {
    texture: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
}

/// Rotates, crops, scales or converts a BGRA8 GPU texture into GPU
/// `ID3D11Texture2D`s in a single `ID3D11VideoProcessor` pass.
pub struct GpuFrameConverter {
    device: ID3D11Device,
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    src_size: (u32, u32),
    dst_size: (u32, u32),
    /// The first is what [`Self::convert`] writes; [`Self::convert_pooled`]
    /// takes turns between them all.
    outputs: FramePool<OutputSlot>,
    output_desc: D3D11_TEXTURE2D_DESC,
    /// Views of the last two textures converted: a screen's frame and its
    /// copy with the pointer take turns as the pointer comes and goes.
    cached_inputs: [Option<(ID3D11Texture2D, ID3D11VideoProcessorInputView)>; 2],
    /// The slot the next new view goes in.
    next_slot: usize,
}

impl std::fmt::Debug for GpuFrameConverter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuFrameConverter")
            .field("src_size", &self.src_size)
            .field("dst_size", &self.dst_size)
            .finish_non_exhaustive()
    }
}

impl GpuFrameConverter {
    /// Creates a video processor and NV12 render-target textures on `device`.
    pub fn nv12(
        device: &ID3D11Device,
        src_size: (u32, u32),
        dst_size: (u32, u32),
    ) -> windows::core::Result<Self> {
        Self::new(device, src_size, dst_size, DXGI_FORMAT_NV12, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY)
    }

    fn new(
        device: &ID3D11Device,
        src_size: (u32, u32),
        dst_size: (u32, u32),
        format: DXGI_FORMAT,
        rotation: D3D11_VIDEO_PROCESSOR_ROTATION,
    ) -> windows::core::Result<Self> {
        let (sw, sh) = src_size;
        let (dw, dh) = dst_size;
        if sw == 0
            || sh == 0
            || dw == 0
            || dh == 0
            || (format == DXGI_FORMAT_NV12 && (!dw.is_multiple_of(2) || !dh.is_multiple_of(2)))
        {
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
            if rotation != D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY {
                let mut caps = D3D11_VIDEO_PROCESSOR_CAPS::default();
                enumerator.GetVideoProcessorCaps(&mut caps)?;
                let formats = enumerator.CheckVideoProcessorFormat(format)?;
                if caps.FeatureCaps & D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32 == 0
                    || formats & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32 == 0
                {
                    // The GDI fallback already captures an upright desktop.
                    return Err(windows::core::Error::from(E_NOTIMPL));
                }
            }
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;
            if rotation != D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY {
                context.VideoProcessorSetStreamRotation(&processor, 0, true, rotation);
            }

            let mut output_desc = D3D11_TEXTURE2D_DESC {
                Width: dw,
                Height: dh,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                // The video processor writes it; hardware encoders read it as a
                // shader resource too (as Chromium gives them), where the driver
                // allows that for the format.
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let first = match create_output(device, &video, &enumerator, &output_desc) {
                Ok(slot) => slot,
                Err(error) => {
                    tracing::debug!(%error, "GPU frame texture can't be a shader resource; using a render target only");
                    output_desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
                    create_output(device, &video, &enumerator, &output_desc)?
                }
            };
            let mut outputs = FramePool::new(MIN_POOLED_FRAMES, MAX_POOLED_FRAMES);
            outputs.push(first);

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
                    if format == DXGI_FORMAT_NV12 {
                        DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
                    } else {
                        DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
                    },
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
                    &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                        _bitfield: if format == DXGI_FORMAT_NV12 { 0x14 } else { 0x24 },
                    },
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
                outputs,
                output_desc,
                cached_inputs: [None, None],
                next_slot: 0,
            })
        }
    }

    /// Returns whether this processor already targets `device`, `src_size`, and `dst_size`.
    pub fn matches(&self, device: &ID3D11Device, src_size: (u32, u32), dst_size: (u32, u32)) -> bool {
        self.device.as_raw() == device.as_raw() && self.src_size == src_size && self.dst_size == dst_size
    }

    /// The texture [`Self::convert`] writes.
    pub fn output(&self) -> &ID3D11Texture2D {
        // The first slot is made with the converter and never removed.
        &self.outputs.get(0).expect("the first output slot").texture
    }

    /// Crops (`src_rect`), scales, and converts `src` into the output texture,
    /// the same one each time: for a frame that's used before the next one.
    pub fn convert(
        &mut self,
        src: &ID3D11Texture2D,
        src_rect: Option<RECT>,
    ) -> windows::core::Result<&ID3D11Texture2D> {
        self.blit(src, src_rect, 0)?;
        Ok(self.output())
    }

    /// Like [`Self::convert`], into a texture nothing holds: for an encoder
    /// that may still read earlier frames. None while all
    /// [`MAX_POOLED_FRAMES`] are held.
    pub fn convert_pooled(
        &mut self,
        src: &ID3D11Texture2D,
        src_rect: Option<RECT>,
    ) -> windows::core::Result<Option<PooledFrame>> {
        let Self { device, video, enumerator, outputs, output_desc, .. } = self;
        let Some((index, busy)) =
            outputs.acquire(|| create_output(device, video, enumerator, output_desc))?
        else {
            return Ok(None);
        };
        let frame = PooledFrame {
            texture: self.outputs.get(index).expect("acquired slot").texture.clone(),
            busy: Some(busy),
        };
        self.blit(src, src_rect, index)?;
        Ok(Some(frame))
    }

    /// How many output textures there are now.
    #[cfg(test)]
    pub fn pooled_frames(&self) -> usize {
        self.outputs.len()
    }

    fn blit(
        &mut self,
        src: &ID3D11Texture2D,
        src_rect: Option<RECT>,
        slot: usize,
    ) -> windows::core::Result<()> {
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
            let cached = self
                .cached_inputs
                .iter()
                .flatten()
                .find(|(cached, _)| cached.as_raw() == src.as_raw())
                .map(|(_, view)| view.clone());
            let input_view = if let Some(view) = cached {
                view
            } else {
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
                self.cached_inputs[self.next_slot] = Some((src.clone(), input_view.clone()));
                self.next_slot = (self.next_slot + 1) % self.cached_inputs.len();
                input_view
            };

            self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&source_rect));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(input_view)),
                ..Default::default()
            };
            let output = self.outputs.get(slot).ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?;
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                &output.view,
                0,
                std::slice::from_ref(&stream),
            );
            drop(ManuallyDrop::take(&mut stream.pInputSurface));
            result?;
            self.device.GetImmediateContext()?.Flush();
            Ok(())
        }
    }
}

/// A texture for the video processor to write, and its view.
fn create_output(
    device: &ID3D11Device,
    video: &ID3D11VideoDevice,
    enumerator: &ID3D11VideoProcessorEnumerator,
    desc: &D3D11_TEXTURE2D_DESC,
) -> windows::core::Result<OutputSlot> {
    // SAFETY: D3D11 texture and view creation on a live device.
    unsafe {
        let mut texture = None;
        device.CreateTexture2D(desc, None, Some(&mut texture))?;
        let texture = texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let mut view = None;
        video.CreateVideoProcessorOutputView(
            &texture,
            enumerator,
            &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            },
            Some(&mut view),
        )?;
        Ok(OutputSlot { texture, view: view.ok_or_else(|| windows::core::Error::from(E_FAIL))? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
    };

    #[test]
    fn desktop_rotation_matches_the_clockwise_gpu_rotation() {
        for (reported, expected) in [
            (DXGI_MODE_ROTATION_UNSPECIFIED, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY),
            (DXGI_MODE_ROTATION_IDENTITY, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY),
            (DXGI_MODE_ROTATION_ROTATE90, D3D11_VIDEO_PROCESSOR_ROTATION_90),
            (DXGI_MODE_ROTATION_ROTATE180, D3D11_VIDEO_PROCESSOR_ROTATION_180),
            (DXGI_MODE_ROTATION_ROTATE270, D3D11_VIDEO_PROCESSOR_ROTATION_270),
        ] {
            assert_eq!(display_rotation(reported), expected);
        }
    }

    const MAIN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn a_pointer_already_in_the_picture_isnt_drawn_again() {
        // Nothing reported yet: draw it.
        assert!(should_draw_pointer(None));
        assert!(should_draw_pointer(Some(true)));
        // Reported hidden as a shape: elsewhere or already in the picture.
        assert!(!should_draw_pointer(Some(false)));
    }

    #[test]
    fn pointer_on_the_main_screen() {
        assert_eq!(pointer_in_frame((100, 200), (0, 0), MAIN, (1920, 1080)), Some((100, 200)));
        assert_eq!(pointer_in_frame((0, 0), (0, 0), MAIN, (1920, 1080)), Some((0, 0)));
        assert_eq!(pointer_in_frame((1919, 1079), (0, 0), MAIN, (1920, 1080)), Some((1919, 1079)));
    }

    #[test]
    fn hotspot_moves_the_image_up_and_left() {
        // An I-beam points from its middle.
        assert_eq!(pointer_in_frame((100, 200), (8, 16), MAIN, (1920, 1080)), Some((92, 184)));
        // Near the corner the image starts off the frame, and DrawIconEx clips it.
        assert_eq!(pointer_in_frame((2, 3), (8, 16), MAIN, (1920, 1080)), Some((-6, -13)));
    }

    #[test]
    fn pointer_on_another_screen_is_left_out() {
        assert_eq!(pointer_in_frame((1920, 10), (0, 0), MAIN, (1920, 1080)), None);
        assert_eq!(pointer_in_frame((10, 1080), (0, 0), MAIN, (1920, 1080)), None);
        assert_eq!(pointer_in_frame((-1, 10), (0, 0), MAIN, (1920, 1080)), None);
    }

    #[test]
    fn screens_left_of_and_above_the_main_one() {
        let left = RECT { left: -2560, top: -360, right: 0, bottom: 1080 };
        assert_eq!(pointer_in_frame((-2560, -360), (0, 0), left, (2560, 1440)), Some((0, 0)));
        assert_eq!(pointer_in_frame((-1, 1079), (1, 1), left, (2560, 1440)), Some((2558, 1438)));
        assert_eq!(pointer_in_frame((0, 0), (0, 0), left, (2560, 1440)), None);
    }

    #[test]
    fn frame_of_another_size_scales_the_spot() {
        assert_eq!(pointer_in_frame((960, 540), (4, 4), MAIN, (3840, 2160)), Some((1916, 1076)));
        assert_eq!(pointer_in_frame((960, 540), (0, 0), MAIN, (960, 540)), Some((480, 270)));
    }

    /// On a real GPU: the pointer lands on a GDI-compatible copy of the
    /// frame where it should, and the video processor takes that copy.
    #[test]
    fn pointer_is_drawn_on_a_copy_of_the_frame_when_a_gpu_is_there() {
        use windows::Win32::{
            Graphics::{
                Direct3D::D3D_DRIVER_TYPE_HARDWARE,
                Direct3D11::{
                    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SUBRESOURCE_DATA,
                    D3D11_USAGE_STAGING,
                },
            },
            UI::WindowsAndMessaging::{IDC_ARROW, LoadCursorW},
        };

        let mut device = None;
        let mut context = None;
        // SAFETY: creates a hardware D3D11 device with owned out-params.
        let created = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        let (Ok(()), Some(device), Some(context)) = (created, device, context) else {
            eprintln!("no hardware D3D11 device");
            return;
        };
        // SAFETY: loads a shared system cursor.
        let Ok(arrow) = (unsafe { LoadCursorW(None, IDC_ARROW) }) else {
            return;
        };

        let (w, h) = (128u32, 96u32);
        let grey = vec![0x80u8; (w * h * 4) as usize];
        let frame_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut frame = None;
        // SAFETY: a texture filled from `grey`, which outlives the call.
        unsafe {
            device
                .CreateTexture2D(
                    &frame_desc,
                    Some(&D3D11_SUBRESOURCE_DATA {
                        pSysMem: grey.as_ptr().cast(),
                        SysMemPitch: w * 4,
                        SysMemSlicePitch: 0,
                    }),
                    Some(&mut frame),
                )
                .expect("frame texture");
        }
        let frame = frame.expect("frame texture");

        let mut overlay = PointerOverlay::default();
        let at = (40, 30);
        overlay.draw(&device, &context, &frame, (w, h), arrow, at).expect("the pointer is drawn");
        let drawn = overlay.texture.clone().expect("overlay texture");

        let mut staging = None;
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..frame_desc
        };
        // SAFETY: a CPU-readable copy of the overlay, mapped and unmapped here.
        let changed: Vec<(u32, u32)> = unsafe {
            device.CreateTexture2D(&staging_desc, None, Some(&mut staging)).expect("staging texture");
            let staging = staging.expect("staging texture");
            context.CopyResource(&staging, &drawn);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).expect("map");
            let mut changed = Vec::new();
            for y in 0..h {
                let row = std::slice::from_raw_parts(
                    mapped.pData.cast::<u8>().add((y * mapped.RowPitch) as usize),
                    (w * 4) as usize,
                );
                for x in 0..w {
                    let px = &row[(x * 4) as usize..(x * 4 + 3) as usize];
                    if px != [0x80, 0x80, 0x80] {
                        changed.push((x, y));
                    }
                }
            }
            context.Unmap(&staging, 0);
            changed
        };
        assert!(!changed.is_empty(), "the pointer shows on the copy");
        let (x0, y0) = (at.0 as u32, at.1 as u32);
        assert!(
            changed.iter().all(|&(x, y)| x >= x0 && y >= y0),
            "the arrow's image starts at its top-left corner"
        );
        assert!(changed.contains(&(x0, y0)), "the arrow's tip is where it points");

        let Ok(mut converter) = GpuFrameConverter::nv12(&device, (w, h), (64, 48)) else {
            eprintln!("no BGRA to NV12 video processor");
            return;
        };
        converter.convert(&drawn, None).expect("the video processor takes the copy");
        converter.convert(&frame, None).expect("and the plain frame, by turns");
        converter.convert(&drawn, None).expect("the copy's view is kept");
    }

    #[test]
    fn a_held_frame_is_never_handed_out_again() {
        let mut pool = FramePool::new(1, 3);
        let made = Cell::new(0);
        let make = || -> Result<u32, ()> {
            made.set(made.get() + 1);
            Ok(made.get())
        };
        let (a, a_busy) = pool.acquire(make).unwrap().unwrap();
        let (b, b_busy) = pool.acquire(make).unwrap().unwrap();
        assert_ne!(a, b, "the first is held, so a second is made");
        a_busy.store(false, Ordering::Release);
        let (c, _c_busy) = pool.acquire(make).unwrap().unwrap();
        assert_eq!(c, a, "a released one is used again before a new one is made");
        assert_eq!(pool.len(), 2);
        let (d, _d_busy) = pool.acquire(make).unwrap().unwrap();
        assert_eq!(pool.len(), 3);
        assert!(![a, b].contains(&d));
        assert!(pool.acquire(make).unwrap().is_none(), "all held and no room: the frame is skipped");
        assert_eq!(made.get(), 3);
        b_busy.store(false, Ordering::Release);
        assert_eq!(pool.acquire(make).unwrap().map(|(i, _)| i), Some(b));
    }

    #[test]
    fn frames_take_turns_between_a_few_even_when_each_is_let_go_at_once() {
        let mut pool = FramePool::new(4, 8);
        let made = Cell::new(0);
        let order: Vec<usize> = (0..10)
            .map(|_| {
                let (index, busy) = pool
                    .acquire(|| -> Result<u32, ()> {
                        made.set(made.get() + 1);
                        Ok(made.get())
                    })
                    .unwrap()
                    .unwrap();
                busy.store(false, Ordering::Release);
                index
            })
            .collect();
        assert_eq!(order, [0, 1, 2, 3, 0, 1, 2, 3, 0, 1]);
        assert_eq!(made.get(), 4);
    }

    #[test]
    fn a_slot_held_past_its_turn_doesnt_shorten_the_turns() {
        let mut pool = FramePool::new(4, 8);
        let mut busy = Vec::new();
        for _ in 0..4 {
            busy.push(pool.acquire(|| Ok::<_, ()>(0)).unwrap().unwrap());
        }
        // The encoder still reads the first when its turn comes; the others
        // were let go at once.
        for (_, flag) in &busy[1..] {
            flag.store(false, Ordering::Release);
        }
        let (index, _) = pool.acquire(|| Ok::<_, ()>(0)).unwrap().unwrap();
        assert_eq!(index, 4, "the second went out only 3 frames ago: a new one is made");
        let (index, _) = pool.acquire(|| Ok::<_, ()>(0)).unwrap().unwrap();
        assert_eq!(index, 1, "and then the turns go on");
    }

    #[test]
    fn free_frames_take_turns() {
        let mut pool = FramePool::new(1, 4);
        for i in 0..3 {
            pool.push(i);
        }
        let order: Vec<usize> = (0..5)
            .map(|_| {
                let (index, busy) = pool.acquire(|| Err::<i32, ()>(())).unwrap().unwrap();
                busy.store(false, Ordering::Release);
                index
            })
            .collect();
        assert_eq!(order, [0, 1, 2, 0, 1]);
        assert!(pool.acquire(|| Err::<i32, ()>(())).is_ok(), "a free one is there, nothing is made");
    }

    #[test]
    fn empty_area_has_no_pointer() {
        let empty = RECT { left: 10, top: 10, right: 10, bottom: 20 };
        assert_eq!(pointer_in_frame((10, 15), (0, 0), empty, (1, 1)), None);
    }
}
