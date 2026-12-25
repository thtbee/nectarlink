// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Restore the monitor's SDR white before reducing scRGB capture to BGRA8.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
            GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
        },
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BUFFER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
                ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
                },
                IDXGIOutput, IDXGIOutput6,
            },
        },
    },
    core::{Error, Interface, Result},
};

pub(super) fn white_nits(output: &IDXGIOutput) -> Option<f32> {
    // SAFETY: the output belongs to the current DXGI factory.
    let desc = unsafe { output.cast::<IDXGIOutput6>().ok()?.GetDesc1().ok()? };
    (desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
        .then(|| nits(white_level(&desc.DeviceName)))
}

fn nits(level: Option<u32>) -> f32 {
    level.filter(|&v| v != 0).map_or(200.0, |v| v as f32 * 80.0 / 1000.0)
}

fn white_level(device: &[u16; 32]) -> Option<u32> {
    let (mut np, mut nm) = (0, 0);
    // SAFETY: the counts describe the allocated arrays. Each request starts with
    // a header whose size and type describe the whole writable packet.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        for path in &paths[..np as usize] {
            // DXGI names the source; the brightness setting belongs to its target.
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                || name.viewGdiDeviceName.split(|&c| c == 0).next() != device.split(|&c| c == 0).next()
            {
                continue;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                SDRWhiteLevel: 0,
            };
            if DisplayConfigGetDeviceInfo(&mut white.header) == 0 {
                return Some(white.SDRWhiteLevel);
            }
        }
    }
    None
}

pub(super) struct ToneMapper {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    display: ID3D11Buffer,
    surfaces: Option<Surfaces>,
}

struct Surfaces {
    size: (u32, u32),
    input: ID3D11Texture2D,
    source: ID3D11ShaderResourceView,
    output: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
}

impl Surfaces {
    fn new(device: &ID3D11Device, size: (u32, u32)) -> Result<Self> {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            ArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        // SAFETY: each view uses its texture's native format on the same device.
        unsafe {
            let (mut input, mut source, mut output, mut target) = (None, None, None, None);
            device.CreateTexture2D(&desc, None, Some(&mut input))?;
            let input = input.ok_or(E_FAIL)?;
            device.CreateShaderResourceView(&input, None, Some(&mut source))?;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            desc.BindFlags |= D3D11_BIND_RENDER_TARGET.0 as u32;
            device.CreateTexture2D(&desc, None, Some(&mut output))?;
            let output = output.ok_or(E_FAIL)?;
            device.CreateRenderTargetView(&output, None, Some(&mut target))?;
            Ok(Self { size, input, source: source.ok_or(E_FAIL)?, output, target: target.ok_or(E_FAIL)? })
        }
    }
}

impl ToneMapper {
    pub(super) fn new(device: &ID3D11Device, white: f32) -> Result<Self> {
        let (mut vertex, mut pixel, mut display) = (None, None, None);
        let values = [80.0 / white, 0.0, 0.0, 0.0];
        // SAFETY: build-time shader blobs and a full 16-byte constant register.
        unsafe {
            device.CreateVertexShader(
                include_bytes!(concat!(env!("OUT_DIR"), "/hdr.vs")),
                None,
                Some(&mut vertex),
            )?;
            device.CreatePixelShader(
                include_bytes!(concat!(env!("OUT_DIR"), "/hdr.ps")),
                None,
                Some(&mut pixel),
            )?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA { pSysMem: values.as_ptr().cast(), ..Default::default() }),
                Some(&mut display),
            )?;
        }
        Ok(Self {
            vertex: vertex.ok_or(E_FAIL)?,
            pixel: pixel.ok_or(E_FAIL)?,
            display: display.ok_or(E_FAIL)?,
            surfaces: None,
        })
    }

    pub(super) fn convert(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        frame: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D> {
        if desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT {
            return Err(Error::from(E_INVALIDARG));
        }
        let size = (desc.Width, desc.Height);
        let surfaces = match &mut self.surfaces {
            Some(s) if s.size == size => s,
            slot => slot.insert(Surfaces::new(device, size)?),
        };
        // SAFETY: capture surfaces may lack shader binding, so sample a private
        // copy. Unbind both views before the video processor or next copy.
        unsafe {
            ctx.CopyResource(&surfaces.input, frame);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.pixel, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.display.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(surfaces.source.clone())]));
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: size.0 as f32,
                Height: size.1 as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            ctx.OMSetRenderTargets(Some(&[Some(surfaces.target.clone())]), None);
            ctx.Draw(3, 0);
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(surfaces.output.clone())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::{
        Direct3D::D3D_DRIVER_TYPE_WARP,
        Direct3D11::{
            D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
            D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_USAGE_STAGING, D3D11CreateDevice,
        },
    };

    use super::*;

    fn linear(rgb: [f32; 3], white: f32) -> [f32; 3] {
        rgb.map(|v| (v * (80.0 / white)).max(0.0))
    }

    fn shoulder(rgb: [f32; 3]) -> [f32; 3] {
        let peak = rgb.into_iter().fold(0.0, f32::max);
        if peak <= 0.8 {
            return rgb;
        }
        let excess = peak - 0.8;
        rgb.map(|v| v * ((0.8 + 0.2 * excess / (0.2 + excess)) / peak))
    }

    #[test]
    fn display_white() {
        assert_eq!(nits(None), 200.0);
        assert_eq!(nits(Some(0)), 200.0);
        assert_eq!(nits(Some(1000)), 80.0);
        assert_eq!(nits(Some(6000)), 480.0);
        assert_eq!(linear([2.5, 1.0, -1.0], nits(Some(2500))), [1.0, 0.4, 0.0]);
    }

    #[test]
    fn highlights_keep_hue() {
        assert_eq!(shoulder([0.8, 0.4, 0.0]), [0.8, 0.4, 0.0]);
        let [r, g, b] = shoulder([4.0, 2.0, 1.0]);
        assert!(r > shoulder([1.0; 3])[0] && r < 1.0);
        assert_eq!([g, b], [r / 2.0, r / 4.0]);
    }

    #[test]
    fn shader_matches_reference_on_warp() -> Result<()> {
        let (mut device, mut context) = (None, None);
        // Two FP16 RGBA pixels: (1, -1, 0, 1) and (4, 2, 1, 1).
        let pixels = [0x3c00_u16, 0xbc00, 0, 0x3c00, 0x4400, 0x4000, 0x3c00, 0x3c00];
        // SAFETY: WARP needs no monitor. The input covers one complete row;
        // read only the two output pixels while the staging resource is mapped.
        let actual = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.ok_or(E_FAIL)?;
            let context = context.ok_or(E_FAIL)?;
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: 2,
                Height: 1,
                ArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let mut input = None;
            device.CreateTexture2D(
                &desc,
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: pixels.as_ptr().cast(),
                    SysMemPitch: 16,
                    ..Default::default()
                }),
                Some(&mut input),
            )?;
            let output =
                ToneMapper::new(&device, 200.0)?.convert(&device, &context, &input.ok_or(E_FAIL)?, &desc)?;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.ok_or(E_FAIL)?;
            context.CopyResource(&staging, &output);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let bytes = *mapped.pData.cast::<[[u8; 4]; 2]>();
            context.Unmap(&staging, 0);
            bytes
        };
        for (pixel, rgb) in actual.into_iter().zip([[1.0, -1.0, 0.0], [4.0, 2.0, 1.0]]) {
            let [r, g, b] = shoulder(linear(rgb, 200.0)).map(|v| {
                let encoded = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (encoded * 255.0).round() as u8
            });
            for (got, expected) in pixel.into_iter().zip([b, g, r, 255]) {
                assert!(got.abs_diff(expected) <= 1, "{pixel:?} vs {:?}", [b, g, r, 255]);
            }
        }
        Ok(())
    }
}
