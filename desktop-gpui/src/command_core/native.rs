//! One analytical draw into GPUI's own device. The command block never
//! owns a swapchain, a device, a presentation loop or a CPU readback.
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

pub(super) struct Session {
    gpu: Mutex<Option<Gpu>>,
    on_error: Mutex<Option<oneshot::Sender<()>>>,
    #[cfg(feature = "ui-replay")]
    draws: AtomicU64,
}

impl Session {
    pub(super) fn new(tx: oneshot::Sender<()>) -> Self {
        Self {
            gpu: Mutex::new(None),
            on_error: Mutex::new(Some(tx)),
            #[cfg(feature = "ui-replay")]
            draws: AtomicU64::new(0),
        }
    }
    #[cfg(feature = "ui-replay")]
    pub(super) fn draws(&self) -> u64 {
        self.draws.load(Ordering::Relaxed)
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
        let mut slot = self
            .session
            .gpu
            .lock()
            .map_err(|_| anyhow::anyhow!("command core state"))?;
        if slot
            .as_ref()
            .is_none_or(|g| g.device.as_raw() != device.as_raw())
        {
            *slot = None;
            #[cfg(feature = "ui-replay")]
            if std::env::var_os("YLMCL_CORE_FORCE_NATIVE_FAILURE").is_some() {
                anyhow::bail!("injected command core failure");
            }
            *slot = Some(Gpu::new(device)?);
        }
        let gpu = slot.as_mut().context("command core device")?;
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
    fn prepare(
        self: Arc<Self>,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Result<D3d11SurfaceView> {
        let result = self.render(device, context);
        if result.is_err()
            && let Ok(mut cb) = self.session.on_error.lock()
            && let Some(tx) = cb.take()
        {
            let _ = tx.send(());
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

struct Gpu {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    constants: ID3D11Buffer,
    target: Option<Target>,
}
impl Gpu {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut vertex, mut pixel, mut constants) = (None, None, None);
        unsafe {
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
            ctx.Draw(3, 0);
            // GPUI's pre_draw restores the window's viewport, bindings and
            // global constants after all native images have been prepared.
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetConstantBuffers(0, Some(&[None]));
        }
    }
}
