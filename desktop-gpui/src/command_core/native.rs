//! Reproject the offline Cycles light groups on GPUI's immediate context.
//! No second device, swap chain, per-frame image upload or CPU readback.
use super::Pose;
use anyhow::{Context, Result, ensure};
use gpui_kit::{D3d11SurfaceSource, D3d11SurfaceView, DevicePixels, size};
#[cfg(feature = "ui-replay")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    core::Interface,
};

const VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/core.vs"));
const PS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/core.ps"));
const _: () = assert!(size_of::<Pose>() == 96);
pub(super) const MAX_EDGE: u32 = 832;

struct Maps<T = image::RgbaImage> {
    base: T,
    energy: T,
}
// The three baked WebP bases are opaque. A 2592-square inspection
// view would otherwise hold both a 19 MiB RGB and a 26 MiB RGBA buffer.
fn decode_base(input: &[u8], edge: u32) -> Result<image::RgbaImage> {
    use image::ImageDecoder;
    let decoder = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(input))?;
    ensure!(decoder.dimensions() == (edge, edge));
    if decoder.color_type() != image::ColorType::Rgb8 {
        return Ok(image::DynamicImage::from_decoder(decoder)?.into_rgba8());
    }
    let mut image = image::RgbaImage::new(edge, edge);
    let n = (edge as usize).pow(2);
    let out: &mut [u8] = image.as_mut();
    decoder.read_image(&mut out[..n * 3])?;
    for i in (0..n).rev() {
        let color = [out[i * 3], out[i * 3 + 1], out[i * 3 + 2], 255];
        out[i * 4..i * 4 + 4].copy_from_slice(&color);
    }
    Ok(image)
}

const ICON_EDGE: u32 = 432;
const DETAIL_EDGE: u32 = 2592;
const CARD_EDGE: u32 = 1296;
const ICON_LIGHTS: (u32, u32) = (1080, 216);
const CARD_LIGHTS: (u32, u32) = (3240, 684);

impl<T> Maps<T> {
    fn load_with(
        detail: bool,
        icon: bool,
        stage: impl Fn(image::RgbaImage) -> Result<T>,
    ) -> Result<Self> {
        // Only embedded, fixed-size, reviewed inputs. Decode on an existing
        // worker, never in layout, paint or the compositor's device thread.
        let (bytes, edge): (&[u8], u32) = if icon {
            (
                include_bytes!("../../assets/core-clay-icon.webp"),
                ICON_EDGE,
            )
        } else if detail {
            (
                include_bytes!("../../assets/core-clay-detail.webp"),
                DETAIL_EDGE,
            )
        } else {
            (include_bytes!("../../assets/core-clay.webp"), CARD_EDGE)
        };
        let base = decode_base(bytes, edge)?;
        ensure!(base.dimensions() == (edge, edge));
        // The concurrent path uploads and drops this allocation *before*
        // allocating the light field. The inspection base alone is 25.6 MiB.
        let base = stage(base)?;
        let (transfer, expected): (&[u8], _) = if icon {
            (
                include_bytes!("../../assets/core-phosphors-icon.png"),
                ICON_LIGHTS,
            )
        } else {
            (
                include_bytes!("../../assets/core-phosphors.png"),
                CARD_LIGHTS,
            )
        };
        let energy =
            image::load_from_memory_with_format(transfer, image::ImageFormat::Png)?.into_rgba8();
        ensure!(energy.dimensions() == expected);
        Ok(Self {
            base,
            energy: stage(energy)?,
        })
    }
}

pub(super) enum Fault {
    DeviceReplaced,
    Unavailable,
}
enum State {
    Upload(Maps),
    Resident(Gpu),
    Unavailable,
}
pub(super) struct Session {
    pub(super) compact: bool,
    state: Mutex<State>,
    on_error: Mutex<Option<oneshot::Sender<Fault>>>,
    #[cfg(feature = "ui-replay")]
    draws: AtomicU64,
}

impl Session {
    pub(super) fn load(
        tx: oneshot::Sender<Fault>,
        detail: bool,
        icon: bool,
        device: Option<ID3D11Device>,
    ) -> Result<Self> {
        #[cfg(feature = "ui-replay")]
        if std::env::var_os("YLMCL_CORE_FORCE_NATIVE_FAILURE").is_some() {
            anyhow::bail!("injected command core failure")
        }
        // No device context access here. Devices without concurrent resource
        // creation retain their previous upload-on-first-draw path.
        if let Some(device) = device
            && let Ok(gpu) = Maps::load_with(detail, icon, |pixels| upload(&device, &pixels))
                .and_then(|maps| Gpu::new(&device, maps))
        {
            return Ok(Self::new(tx, icon, State::Resident(gpu)));
        }
        Ok(Self::new(
            tx,
            icon,
            State::Upload(Maps::load_with(detail, icon, Ok)?),
        ))
    }

    fn new(tx: oneshot::Sender<Fault>, compact: bool, state: State) -> Self {
        Self {
            compact,
            state: Mutex::new(state),
            on_error: Mutex::new(Some(tx)),
            #[cfg(feature = "ui-replay")]
            draws: AtomicU64::new(0),
        }
    }
    #[cfg(feature = "ui-replay")]
    pub(super) fn draws(&self) -> u64 {
        self.draws.load(Ordering::Relaxed)
    }
    fn signal(&self, problem: Fault) {
        if let Ok(mut once) = self.on_error.lock()
            && let Some(tx) = once.take()
        {
            let _ = tx.send(problem);
        }
    }
}

pub(super) struct Frame {
    pub session: Arc<Session>,
    pub pose: Pose,
}

impl Frame {
    fn render(&self, device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<D3d11SurfaceView> {
        let extent = self.pose.size as u32;
        ensure!((1..=MAX_EDGE).contains(&extent));
        let mut state = self
            .session
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("command core state"))?;
        if matches!(*state, State::Upload(_)) {
            let State::Upload(maps) = std::mem::replace(&mut *state, State::Unavailable) else {
                unreachable!()
            };
            let textures = Maps {
                base: upload(device, &maps.base)?,
                energy: upload(device, &maps.energy)?,
            };
            *state = State::Resident(Gpu::new(device, textures)?);
            // The GPU now owns both textures. Drop all CPU pixels here.
        }
        let State::Resident(gpu) = &mut *state else {
            anyhow::bail!("core rendering unavailable")
        };
        if gpu.device.as_raw() != device.as_raw() {
            *state = State::Unavailable;
            self.session.signal(Fault::DeviceReplaced);
            anyhow::bail!("core compositor replaced");
        }
        if gpu.target.as_ref().is_none_or(|t| t.extent != extent) {
            gpu.target = None;
            gpu.target = Some(Target::new(device, extent)?);
        }
        let target = gpu.target.as_ref().context("command core target")?;
        if target.drawn.get() != Some(self.pose) {
            gpu.draw(ctx, &self.pose, target);
            target.drawn.set(Some(self.pose));
            #[cfg(feature = "ui-replay")]
            self.session.draws.fetch_add(1, Ordering::Relaxed);
        }
        let edge = DevicePixels(extent as i32);
        Ok(D3d11SurfaceView::new(
            target.image.clone(),
            size(edge, edge),
        ))
    }
}

impl D3d11SurfaceSource for Frame {
    fn texture_bytes(&self) -> u64 {
        // The transfer map and base are both uploaded as RGBA8.
        let (edge, (w, h)) = if self.session.compact {
            (ICON_EDGE, ICON_LIGHTS)
        } else if self.pose.quality == 3.0 {
            (DETAIL_EDGE, CARD_LIGHTS)
        } else {
            (CARD_EDGE, CARD_LIGHTS)
        };
        4 * (u64::from(edge).pow(2) + u64::from(w) * u64::from(h))
    }

    fn prepare(
        self: Arc<Self>,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Result<D3d11SurfaceView> {
        let result = self.render(device, context);
        if result.is_err() {
            self.session.signal(Fault::Unavailable);
        }
        result
    }
}

struct Target {
    extent: u32,
    render: ID3D11RenderTargetView,
    image: ID3D11ShaderResourceView,
    drawn: std::cell::Cell<Option<Pose>>,
}
impl Target {
    fn new(device: &ID3D11Device, extent: u32) -> Result<Self> {
        let (mut texture, mut render, mut image) = (None, None, None);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: extent,
            Height: extent,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("core texture")?;
            device.CreateRenderTargetView(&texture, None, Some(&mut render))?;
            device.CreateShaderResourceView(&texture, None, Some(&mut image))?;
        }
        Ok(Self {
            extent,
            render: render.context("core target")?,
            image: image.context("core sample view")?,
            drawn: Default::default(),
        })
    }
}

fn upload(device: &ID3D11Device, source: &image::RgbaImage) -> Result<ID3D11ShaderResourceView> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: source.width(),
        Height: source.height(),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: source.as_ptr().cast(),
        SysMemPitch: source.width() * 4,
        SysMemSlicePitch: 0,
    };
    let (mut tex, mut view) = (None, None);
    // CreateTexture2D copies the tightly packed, four-byte texels.
    unsafe {
        device.CreateTexture2D(&desc, Some(&data), Some(&mut tex))?;
        device.CreateShaderResourceView(
            tex.as_ref().context("core atlas texture")?,
            None,
            Some(&mut view),
        )?;
    }
    view.context("core atlas view")
}

struct Gpu {
    base: ID3D11ShaderResourceView,
    energy: ID3D11ShaderResourceView,
    bilinear: ID3D11SamplerState,
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    constants: ID3D11Buffer,
    target: Option<Target>,
}
impl Gpu {
    fn new(device: &ID3D11Device, maps: Maps<ID3D11ShaderResourceView>) -> Result<Self> {
        let mut bilinear = None;
        let desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxAnisotropy: 1,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let (mut vertex, mut pixel, mut constants) = (None, None, None);
        unsafe {
            device.CreateSamplerState(&desc, Some(&mut bilinear))?;
            device.CreateVertexShader(VS, None, Some(&mut vertex))?;
            device.CreatePixelShader(PS, None, Some(&mut pixel))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Pose>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
        }
        Ok(Self {
            base: maps.base,
            energy: maps.energy,
            bilinear: bilinear.context("core bilinear sampler")?,
            device: device.clone(),
            vertex: vertex.context("core vertex shader")?,
            pixel: pixel.context("core pixel shader")?,
            constants: constants.context("core pose")?,
            target: None,
        })
    }
    fn draw(&self, ctx: &ID3D11DeviceContext, pose: &Pose, target: &Target) {
        let viewport = D3D11_VIEWPORT {
            Width: pose.size,
            Height: pose.size,
            MaxDepth: 1.,
            ..Default::default()
        };
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.VSSetShaderResources(0, Some(&[None]));
            ctx.UpdateSubresource(
                &self.constants,
                0,
                None,
                bytemuck::bytes_of(pose).as_ptr().cast(),
                0,
                0,
            );
            ctx.OMSetRenderTargets(Some(&[Some(target.render.clone())]), None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.OMSetDepthStencilState(None, 0);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.pixel, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.bilinear.clone())]));
            ctx.PSSetShaderResources(
                0,
                Some(&[Some(self.base.clone()), Some(self.energy.clone())]),
            );
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.PSSetSamplers(0, Some(&[None]));
            // GPUI's pre_draw restores the window's viewport, bindings and
            // global constants after all native images have been prepared.
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetConstantBuffers(0, Some(&[None]));
        }
    }
}

#[cfg(all(test, feature = "ui-replay"))]
mod frames;

// Compare the two conversion paths on the exact shipping textures, including
// the high-resolution inspector which has a different width from the card.
#[cfg(test)]
#[test]
fn command_maps_match_standard_decode_byte_for_byte() {
    for (bytes, edge) in [
        (
            include_bytes!("../../assets/core-clay.webp").as_slice(),
            1296,
        ),
        (
            include_bytes!("../../assets/core-clay-detail.webp").as_slice(),
            2592,
        ),
        (
            include_bytes!("../../assets/core-clay-icon.webp").as_slice(),
            432,
        ),
    ] {
        let original = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
            .unwrap()
            .into_rgba8();
        let next = decode_base(bytes, edge).unwrap();
        assert_eq!(original.dimensions(), next.dimensions());
        assert!(original.as_raw() == next.as_raw());
    }
}
