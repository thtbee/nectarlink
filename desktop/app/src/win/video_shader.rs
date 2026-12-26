// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Draws 10-bit and HDR video as SDR on the graphics card (`video.hlsl`).
//! Windows' own video processor may do it too, but what it makes of HDR is up
//! to the driver.

#![allow(unsafe_code)]

use nectarlink_desktop_logic::{video_colors::PictureColors, video_file::Transfer};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D},
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
                D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_SAMPLER_DESC,
                D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_SUBRESOURCE_DATA,
                D3D11_TEX2D_SRV, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
                ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
                ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::Common::{
                DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_FORMAT_R8_UNORM,
                DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM, DXGI_SAMPLE_DESC,
            },
        },
    },
    core::{Error, Interface, Result},
};

/// `video.hlsl`'s constants.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    extent: [f32; 2],
    codes: f32,
    curve: f32,
    weights: [f32; 4],
    range: [f32; 4],
}

impl Look {
    fn new(colors: PictureColors, wide: bool, extent: [f32; 2]) -> Look {
        let [black, luma, chroma] = colors.range();
        Look {
            extent,
            // P010 keeps its 10 bits at the top of 16.
            codes: if wide { 65535.0 / 64.0 } else { 1020.0 },
            curve: match colors.transfer {
                Transfer::Sdr => 0.0,
                Transfer::Hlg => 1.0,
                Transfer::Pq => 2.0,
            },
            weights: colors.weights(),
            range: [black, luma, chroma, 0.0],
        }
    }
}

/// The picture being drawn, in a texture shaders can read: a decoder's own
/// can't be.
struct Planes {
    desc: (u32, u32, DXGI_FORMAT),
    texture: ID3D11Texture2D,
    luma: ID3D11ShaderResourceView,
    chroma: ID3D11ShaderResourceView,
}

pub(super) struct VideoShader {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    look: Option<(Look, ID3D11Buffer)>,
    planes: Option<Planes>,
}

impl VideoShader {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut vertex, mut pixel, mut sampler) = (None, None, None);
        // SAFETY: shader blobs made when the app was built, and plain
        // Direct3D calls with owned values.
        unsafe {
            device.CreateVertexShader(
                include_bytes!(concat!(env!("OUT_DIR"), "/video.vs")),
                None,
                Some(&mut vertex),
            )?;
            device.CreatePixelShader(
                include_bytes!(concat!(env!("OUT_DIR"), "/video.ps")),
                None,
                Some(&mut pixel),
            )?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
        }
        Ok(Self {
            device: device.clone(),
            vertex: vertex.ok_or(E_FAIL)?,
            pixel: pixel.ok_or(E_FAIL)?,
            sampler: sampler.ok_or(E_FAIL)?,
            look: None,
            planes: None,
        })
    }

    pub(super) fn is_on(&self, device: &ID3D11Device) -> bool {
        self.device.as_raw() == device.as_raw()
    }

    /// Draws the `visible` part of `source[index]` over all of `target`,
    /// which is `size` big.
    pub(super) fn draw(
        &mut self,
        (source, index): (&ID3D11Texture2D, u32),
        visible: (u32, u32),
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        colors: PictureColors,
    ) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Direct3D calls on live objects of one device.
        let context = unsafe {
            source.GetDesc(&mut desc);
            self.device.GetImmediateContext()?
        };
        let want = (desc.Width, desc.Height, desc.Format);
        if self.planes.as_ref().is_none_or(|planes| planes.desc != want) {
            self.planes = Some(Planes::new(&self.device, want)?);
        }
        let planes = self.planes.as_ref().ok_or(E_FAIL)?;
        let extent =
            [visible.0 as f32 / desc.Width.max(1) as f32, visible.1 as f32 / desc.Height.max(1) as f32];
        let look = Look::new(colors, desc.Format == DXGI_FORMAT_P010, extent);
        let views = [Some(planes.luma.clone()), Some(planes.chroma.clone())];
        let texture = planes.texture.clone();
        self.set_look(look)?;
        // The decoder's threads use this context too: nothing of theirs may
        // come in between.
        let one_at_a_time = context.cast::<ID3D11Multithread>().ok();
        // SAFETY: as above; every Enter has its Leave.
        unsafe {
            if let Some(lock) = &one_at_a_time {
                lock.Enter();
            }
            context.CopySubresourceRegion(&texture, 0, 0, 0, 0, source, index, None);
            self.paint(&context, &views, target, size);
            context.Flush();
            if let Some(lock) = &one_at_a_time {
                lock.Leave();
            }
        }
        Ok(())
    }

    fn set_look(&mut self, look: Look) -> Result<()> {
        if self.look.as_ref().is_some_and(|(set, _)| *set == look) {
            return Ok(());
        }
        let mut buffer = None;
        // SAFETY: the constants are read while the buffer is made; their size
        // is a multiple of 16, as it must be.
        unsafe {
            self.device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Look>() as u32,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: std::ptr::from_ref(&look).cast(),
                    ..Default::default()
                }),
                Some(&mut buffer),
            )?;
        }
        self.look = Some((look, buffer.ok_or(E_FAIL)?));
        Ok(())
    }

    /// SAFETY: the views and the target belong to `context`'s device.
    unsafe fn paint(
        &self,
        context: &ID3D11DeviceContext,
        planes: &[Option<ID3D11ShaderResourceView>; 2],
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
    ) {
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.pixel, None);
            let look = [self.look.as_ref().map(|(_, buffer)| buffer.clone())];
            context.VSSetConstantBuffers(0, Some(&look));
            context.PSSetConstantBuffers(0, Some(&look));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            context.PSSetShaderResources(0, Some(planes));
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: size.0 as f32,
                Height: size.1 as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            context.Draw(3, 0);
            context.OMSetRenderTargets(None, None);
            context.PSSetShaderResources(0, Some(&[None, None]));
        }
    }
}

impl Planes {
    fn new(device: &ID3D11Device, desc: (u32, u32, DXGI_FORMAT)) -> Result<Planes> {
        let (luma, chroma) = match desc.2 {
            DXGI_FORMAT_NV12 => (DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM),
            DXGI_FORMAT_P010 => (DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM),
            _ => return Err(Error::from(E_INVALIDARG)),
        };
        let mut texture = None;
        // SAFETY: plain Direct3D calls with owned values.
        unsafe {
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: desc.0,
                    Height: desc.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: desc.2,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
        }
        let texture = texture.ok_or(E_FAIL)?;
        // The format says which plane a view is of.
        let view = |format| {
            let mut view = None;
            // SAFETY: as above.
            unsafe {
                device.CreateShaderResourceView(
                    &texture,
                    Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                        Format: format,
                        ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
                        },
                    }),
                    Some(&mut view),
                )?;
            }
            view.ok_or_else(|| Error::from(E_FAIL))
        };
        let (luma, chroma) = (view(luma)?, view(chroma)?);
        Ok(Planes { desc, texture, luma, chroma })
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_desktop_logic::video_colors::to_rgb;
    use windows::Win32::Graphics::{
        Direct3D::D3D_DRIVER_TYPE_WARP,
        Direct3D11::{
            D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
            D3D11_SDK_VERSION, D3D11_USAGE_STAGING, D3D11CreateDevice,
        },
        Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
    };

    use super::*;

    /// Windows' own software device: needs no graphics card.
    fn warp() -> ID3D11Device {
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                Default::default(),
                Default::default(),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
            .unwrap();
        }
        device.unwrap()
    }

    fn texture(
        device: &ID3D11Device,
        size: (u32, u32),
        format: DXGI_FORMAT,
        bind: i32,
        pixels: Option<(&[u8], u32)>,
    ) -> Result<ID3D11Texture2D> {
        let staging = bind == 0;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: bind as u32,
            CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let data = pixels.map(|(bytes, pitch)| D3D11_SUBRESOURCE_DATA {
            pSysMem: bytes.as_ptr().cast(),
            SysMemPitch: pitch,
            SysMemSlicePitch: 0,
        });
        let mut texture = None;
        unsafe {
            device.CreateTexture2D(&desc, data.as_ref().map(std::ptr::from_ref), Some(&mut texture))?;
        }
        Ok(texture.unwrap())
    }

    fn read(device: &ID3D11Device, target: &ID3D11Texture2D, size: (u32, u32)) -> Vec<[u8; 4]> {
        let staging = texture(device, size, DXGI_FORMAT_R8G8B8A8_UNORM, 0, None).unwrap();
        unsafe {
            let context = device.GetImmediateContext().unwrap();
            context.CopyResource(&staging, target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).unwrap();
            let mut out = Vec::new();
            for y in 0..size.1 as usize {
                let row = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize).cast::<[u8; 4]>();
                out.extend_from_slice(std::slice::from_raw_parts(row, size.0 as usize));
            }
            context.Unmap(&staging, 0);
            out
        }
    }

    fn target(device: &ID3D11Device, size: (u32, u32)) -> (ID3D11Texture2D, ID3D11RenderTargetView) {
        let target =
            texture(device, size, DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_RENDER_TARGET.0, None).unwrap();
        let mut view = None;
        unsafe { device.CreateRenderTargetView(&target, None, Some(&mut view)).unwrap() };
        (target, view.unwrap())
    }

    /// One color through the shader, from planes of their own.
    fn shaded(shader: &mut VideoShader, codes: [u16; 3], wide: bool, colors: PictureColors) -> [u8; 4] {
        let device = shader.device.clone();
        let sample = |code: u16| {
            if wide { (code << 6).to_le_bytes().to_vec() } else { vec![(code >> 2) as u8] }
        };
        let luma: Vec<u8> = sample(codes[0]).repeat(4);
        let chroma = [sample(codes[1]), sample(codes[2])].concat();
        let (one, two) = if wide {
            (DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM)
        } else {
            (DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM)
        };
        let bind = D3D11_BIND_SHADER_RESOURCE.0;
        let plane = |size, format, bytes: &[u8]| {
            let pitch = bytes.len() as u32 / if size == (2, 2) { 2 } else { 1 };
            let texture = texture(&device, size, format, bind, Some((bytes, pitch))).unwrap();
            let mut view = None;
            unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view)).unwrap() };
            view
        };
        let planes = [plane((2, 2), one, &luma), plane((1, 1), two, &chroma)];
        let (texture, view) = target(&device, (1, 1));
        shader.set_look(Look::new(colors, wide, [1.0, 1.0])).unwrap();
        unsafe { shader.paint(&device.GetImmediateContext().unwrap(), &planes, &view, (1, 1)) };
        read(&device, &texture, (1, 1))[0]
    }

    /// Every curve and set of colors, held to the sums the slow path does.
    #[test]
    fn it_shows_what_the_sums_say() {
        let mut shader = VideoShader::new(&warp()).unwrap();
        let hdr = |transfer| PictureColors { transfer, bt2020: true, ..Default::default() };
        for (colors, wide) in [
            (hdr(Transfer::Hlg), true),
            (hdr(Transfer::Pq), true),
            (hdr(Transfer::Sdr), true),
            (PictureColors::default(), true),
            (PictureColors::default(), false),
            (PictureColors { bt601: true, ..Default::default() }, false),
            (PictureColors { full_range: true, ..Default::default() }, false),
        ] {
            for luma in [64u16, 200, 396, 572, 720, 940] {
                for (cb, cr) in [(512u16, 512u16), (400, 600), (640, 448)] {
                    let got = shaded(&mut shader, [luma, cb, cr], wide, colors);
                    let want = to_rgb(luma.into(), cb.into(), cr.into(), colors);
                    for (got, want) in got.into_iter().zip(want) {
                        let want = (want * 255.0).round() as i32;
                        assert!(
                            (i32::from(got) - want).abs() <= 2,
                            "{colors:?} {luma} {cb} {cr}: {got} for {want}"
                        );
                    }
                }
            }
        }
    }

    /// A whole P010 picture, cut to what's visible and made smaller.
    #[test]
    fn a_decoders_picture_is_cut_and_fitted() {
        let device = warp();
        let mut shader = VideoShader::new(&device).unwrap();
        // 64 x 64 with 64 x 48 of it visible: black left, white right, and
        // full brightness below, which must not show.
        let mut bytes = Vec::new();
        for y in 0..64u32 {
            for x in 0..64u32 {
                let code: u16 = if y >= 48 {
                    1023
                } else if x < 32 {
                    64
                } else {
                    721
                };
                bytes.extend((code << 6).to_le_bytes());
            }
        }
        bytes.extend((512u16 << 6).to_le_bytes().repeat(64 * 32));
        let bind = D3D11_BIND_SHADER_RESOURCE.0;
        let source = match texture(&device, (64, 64), DXGI_FORMAT_P010, bind, Some((&bytes, 128))) {
            Ok(source) => source,
            // CI's Windows has them: not skipped there.
            Err(e) if std::env::var_os("CI").is_none() => {
                eprintln!("this device has no P010 textures: {e}");
                return;
            }
            Err(e) => panic!("no P010 texture: {e}"),
        };
        let (texture, view) = target(&device, (32, 24));
        let colors = PictureColors { transfer: Transfer::Hlg, bt2020: true, ..Default::default() };
        shader.draw((&source, 0), (64, 48), &view, (32, 24), colors).unwrap();
        let shown = read(&device, &texture, (32, 24));
        for y in 0..24 {
            assert!(shown[y * 32][0] <= 2, "black at row {y}");
            let white = shown[y * 32 + 31][0];
            assert!((235..=250).contains(&white), "white at row {y}: {white}");
        }
    }
}
