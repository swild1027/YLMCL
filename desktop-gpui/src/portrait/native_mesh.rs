//! The inventory and wardrobe share GPUI's device, each with a retained target.
use anyhow::{Context, Result, ensure};
use gpui_kit::{D3d11SurfaceSource, D3d11SurfaceView, DevicePixels, size};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    core::{Interface, s},
};

const VS: &[u8] = include_bytes!("native_mesh.vs.cso");
const PS: &[u8] = include_bytes!("native_mesh.ps.cso");
const VERTEX_BYTES: u32 = std::mem::size_of::<super::mesh::Vertex>() as u32;
const _: () = assert!(VERTEX_BYTES == 40);
const MAX_VERTICES: usize = 450;

pub struct MeshSources {
    pub skin: Arc<super::skin::Skin>,
    pub nameplate: Option<image::RgbaImage>,
}

#[derive(Default)]
pub struct NativeMeshSession {
    gpu: Mutex<Option<Gpu>>,
    // One spare per visible model. Old GPUI scenes can still reference
    // earlier poses, so only the final owner may recycle a vertex allocation.
    spare: Mutex<Vec<super::mesh::Vertex>>,
    failed: AtomicBool,
    on_failure: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl NativeMeshSession {
    pub fn new(on_failure: impl FnOnce() + Send + 'static) -> Self {
        Self {
            on_failure: Mutex::new(Some(Box::new(on_failure))),
            ..Self::default()
        }
    }
    pub fn take_vertices(&self) -> Vec<super::mesh::Vertex> {
        std::mem::take(&mut *self.spare.lock().unwrap())
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

pub struct NativeMeshFrame {
    pub session: Arc<NativeMeshSession>,
    pub sources: Arc<MeshSources>,
    pub vertices: Vec<super::mesh::Vertex>,
    pub body: u32,
    pub width: u32,
    pub height: u32,
}
impl Drop for NativeMeshFrame {
    fn drop(&mut self) {
        let mut spare = self.session.spare.lock().unwrap();
        if self.vertices.capacity() <= MAX_VERTICES && self.vertices.capacity() > spare.capacity() {
            self.vertices.clear();
            *spare = std::mem::take(&mut self.vertices);
        }
    }
}
impl NativeMeshFrame {
    pub(crate) fn paint(
        self: &Arc<Self>,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
    ) -> Result<ID3D11ShaderResourceView> {
        let result = (|| {
            let mut slot = self
                .session
                .gpu
                .lock()
                .map_err(|_| anyhow::anyhow!("native portrait state poisoned"))?;
            if slot
                .as_ref()
                .is_some_and(|g| g.device.as_raw() != device.as_raw())
            {
                *slot = None;
            }
            if slot.is_none() {
                #[cfg(feature = "ui-replay")]
                if std::env::var_os(if self.sources.nameplate.is_some() {
                    "YLMCL_WARDROBE_FORCE_NATIVE_FAILURE"
                } else {
                    "YLMCL_INVENTORY_FORCE_NATIVE_FAILURE"
                })
                .is_some()
                {
                    anyhow::bail!("injected native portrait failure");
                }
                *slot = Some(Gpu::new(device)?);
                #[cfg(feature = "ui-replay")]
                eprintln!(
                    "{}-native,compositor-device-reused",
                    if self.sources.nameplate.is_some() {
                        "wardrobe"
                    } else {
                        "inventory"
                    }
                );
            }
            slot.as_mut().unwrap().frame(self, ctx)
        })();
        if let Err(_reason) = &result {
            #[cfg(feature = "ui-replay")]
            eprintln!(
                "{}-native,render-error,{}",
                if self.sources.nameplate.is_some() {
                    "wardrobe"
                } else {
                    "inventory"
                },
                _reason
            );
            if let Ok(mut slot) = self.session.gpu.lock() {
                *slot = None;
            }
            self.session.failed.store(true, Ordering::Release);
            let callback = self
                .session
                .on_failure
                .lock()
                .ok()
                .and_then(|mut f| f.take());
            if let Some(callback) = callback {
                callback();
            }
        }
        result
    }
}

impl D3d11SurfaceSource for NativeMeshFrame {
    fn texture_bytes(&self) -> u64 {
        // Colour and depth targets, excluding any resize headroom.
        8 * u64::from(self.width) * u64::from(self.height)
    }

    fn prepare(
        self: Arc<Self>,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Result<D3d11SurfaceView> {
        let view = self.paint(device, context)?;
        Ok(D3d11SurfaceView::new(
            view,
            size(
                DevicePixels(self.width as i32),
                DevicePixels(self.height as i32),
            ),
        ))
    }
}

struct Source {
    identity: Arc<MeshSources>,
    skin: ID3D11ShaderResourceView,
    plate: Option<ID3D11ShaderResourceView>,
}
struct Target {
    size: (u32, u32),
    rtv: ID3D11RenderTargetView,
    colors: ID3D11ShaderResourceView,
    depth: ID3D11DepthStencilView,
}

struct Gpu {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    geometry: ID3D11Buffer,
    blend: ID3D11BlendState,
    less: ID3D11DepthStencilState,
    through: ID3D11DepthStencilState,
    source: Option<Source>,
    target: Option<Target>,
    drawn: Weak<NativeMeshFrame>,
}

fn tex_desc(
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    bind: D3D11_BIND_FLAG,
) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        ..Default::default()
    }
}
fn uploaded(device: &ID3D11Device, source: &image::RgbaImage) -> Result<ID3D11ShaderResourceView> {
    ensure!(source.width() > 0 && source.height() > 0);
    let desc = tex_desc(
        source.width(),
        source.height(),
        DXGI_FORMAT_R8G8B8A8_UNORM,
        D3D11_BIND_SHADER_RESOURCE,
    );
    let input = D3D11_SUBRESOURCE_DATA {
        pSysMem: source.as_ptr().cast(),
        SysMemPitch: source.width() * 4,
        SysMemSlicePitch: 0,
    };
    let mut tex = None;
    let mut view = None;
    unsafe {
        device.CreateTexture2D(&desc, Some(&input), Some(&mut tex))?;
        device.CreateShaderResourceView(
            tex.as_ref().context("source texture missing")?,
            None,
            Some(&mut view),
        )?;
    }
    view.context("source view missing")
}
impl Target {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let mut color = None;
        let mut depth = None;
        let mut rtv = None;
        let mut colors = None;
        let mut depth_view = None;
        unsafe {
            device.CreateTexture2D(
                &tex_desc(
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                ),
                None,
                Some(&mut color),
            )?;
            let color = color.as_ref().context("native color missing")?;
            device.CreateRenderTargetView(color, None, Some(&mut rtv))?;
            device.CreateShaderResourceView(color, None, Some(&mut colors))?;
            device.CreateTexture2D(
                &tex_desc(
                    width,
                    height,
                    DXGI_FORMAT_D32_FLOAT,
                    D3D11_BIND_DEPTH_STENCIL,
                ),
                None,
                Some(&mut depth),
            )?;
            device.CreateDepthStencilView(
                depth.as_ref().context("native depth missing")?,
                None,
                Some(&mut depth_view),
            )?;
        }
        Ok(Self {
            size: (width, height),
            rtv: rtv.context("native render view")?,
            colors: colors.context("native sample view")?,
            depth: depth_view.context("native depth view")?,
        })
    }
}
/// Keep ordinary drags inside one allocation. Moving to a much lower DPI
/// also relinquishes the old high-water mark without a timer or readback.
fn inventory_capacity(current: Option<(u32, u32)>, want: (u32, u32)) -> (u32, u32) {
    let axis = |old: u32, new: u32| {
        if old >= new && old <= new * 2 {
            old
        } else {
            new.next_multiple_of(64)
        }
    };
    let (w, h) = current.unwrap_or_default();
    (axis(w, want.0), axis(h, want.1))
}

impl Gpu {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let mut vertex = None;
        let mut pixel = None;
        let mut layout = None;
        let mut geometry = None;
        let mut blend = None;
        let inputs = [
            (s!("POSITION"), DXGI_FORMAT_R32G32B32A32_FLOAT, 0),
            (s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 16),
            (s!("COLOR"), DXGI_FORMAT_R32G32B32A32_FLOAT, 24),
        ]
        .map(|(semantic, format, offset)| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: semantic,
            Format: format,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        });
        let mut blending = D3D11_BLEND_DESC::default();
        blending.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let stencil = |through| -> Result<ID3D11DepthStencilState> {
            let mut s = None;
            unsafe {
                device.CreateDepthStencilState(
                    &D3D11_DEPTH_STENCIL_DESC {
                        DepthEnable: true.into(),
                        DepthWriteMask: if through {
                            D3D11_DEPTH_WRITE_MASK_ZERO
                        } else {
                            D3D11_DEPTH_WRITE_MASK_ALL
                        },
                        DepthFunc: if through {
                            D3D11_COMPARISON_ALWAYS
                        } else {
                            D3D11_COMPARISON_LESS
                        },
                        ..Default::default()
                    },
                    Some(&mut s),
                )?;
            }
            s.context("native depth state")
        };
        unsafe {
            device.CreateVertexShader(VS, None, Some(&mut vertex))?;
            device.CreatePixelShader(PS, None, Some(&mut pixel))?;
            device.CreateInputLayout(&inputs, VS, Some(&mut layout))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: MAX_VERTICES as u32 * VERTEX_BYTES,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut geometry),
            )?;
            device.CreateBlendState(&blending, Some(&mut blend))?;
        }
        Ok(Self {
            device: device.clone(),
            vertex: vertex.context("native vertex")?,
            pixel: pixel.context("native pixel")?,
            layout: layout.context("native layout")?,
            geometry: geometry.context("native geometry")?,
            blend: blend.context("native blend")?,
            through: stencil(true)?,
            less: stencil(false)?,
            source: None,
            target: None,
            drawn: Weak::new(),
        })
    }
    fn frame(
        &mut self,
        frame: &Arc<NativeMeshFrame>,
        ctx: &ID3D11DeviceContext,
    ) -> Result<ID3D11ShaderResourceView> {
        let count = frame.vertices.len();
        ensure!((1..=4096).contains(&frame.width) && (1..=4096).contains(&frame.height));
        ensure!(
            count <= MAX_VERTICES
                && (frame.body as usize <= count)
                && (count == frame.body as usize || count == frame.body as usize + 18)
        );
        if self
            .drawn
            .upgrade()
            .is_some_and(|old| Arc::ptr_eq(&old, frame))
        {
            return Ok(self
                .target
                .as_ref()
                .context("cached target")?
                .colors
                .clone());
        }
        if self
            .source
            .as_ref()
            .is_none_or(|s| !Arc::ptr_eq(&s.identity, &frame.sources))
        {
            self.source = Some(Source {
                identity: frame.sources.clone(),
                skin: uploaded(&self.device, &frame.sources.skin.pixels)?,
                plate: frame
                    .sources
                    .nameplate
                    .as_ref()
                    .map(|p| uploaded(&self.device, p))
                    .transpose()?,
            });
        }
        // The sprite samples the top left logical rectangle using the actual
        // backing dimensions. Never stretch the player or quantize its pose.
        let want = (frame.width, frame.height);
        let capacity = if frame.sources.nameplate.is_none() {
            inventory_capacity(self.target.as_ref().map(|t| t.size), want)
        } else {
            want
        };
        if self.target.as_ref().is_none_or(|t| t.size != capacity) {
            drop(self.target.take());
            self.target = Some(Target::new(&self.device, capacity.0, capacity.1)?);
        }
        let t = self.target.as_ref().unwrap();
        let s = self.source.as_ref().unwrap();
        let viewport = D3D11_VIEWPORT {
            Width: frame.width as f32,
            Height: frame.height as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
            ..Default::default()
        };
        unsafe {
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(
                &self.geometry,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut map),
            )?;
            std::ptr::copy_nonoverlapping(
                frame.vertices.as_ptr().cast::<u8>(),
                map.pData.cast::<u8>(),
                count * VERTEX_BYTES as usize,
            );
            ctx.Unmap(&self.geometry, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.VSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(Some(&[Some(t.rtv.clone())]), &t.depth);
            ctx.ClearRenderTargetView(&t.rtv, &[0.; 4]);
            ctx.ClearDepthStencilView(&t.depth, D3D11_CLEAR_DEPTH.0, 1., 0);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.OMSetBlendState(&self.blend, None, u32::MAX);
            ctx.OMSetDepthStencilState(&self.less, 0);
            ctx.IASetInputLayout(&self.layout);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetVertexBuffers(
                0,
                1,
                Some([Some(self.geometry.clone())].as_ptr()),
                Some(&VERTEX_BYTES),
                Some(&0),
            );
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.pixel, None);
            ctx.PSSetShaderResources(0, Some(&[Some(s.skin.clone())]));
            ctx.Draw(frame.body, 0);
            if count > frame.body as usize
                && let Some(plate) = &s.plate
            {
                ctx.PSSetShaderResources(0, Some(&[Some(plate.clone())]));
                ctx.OMSetDepthStencilState(&self.through, 0);
                ctx.Draw(12, frame.body);
                ctx.OMSetDepthStencilState(&self.less, 0);
                ctx.Draw(6, frame.body + 12);
            }
            // Return the immediate context to GPUI's inputless sprite pipelines.
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.IASetInputLayout(None);
            ctx.IASetVertexBuffers(0, 1, Some([None].as_ptr()), Some(&0), Some(&0));
        }
        self.drawn = Arc::downgrade(frame);
        Ok(t.colors.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::inventory_capacity;
    #[test]
    fn inventory_keeps_texels_while_resizing_and_releases_large_targets() {
        let mut cap = inventory_capacity(None, (219, 309));
        assert_eq!(cap, (256, 320));
        for n in 0..36 {
            cap = inventory_capacity(Some(cap), (219 - n, 309 - n));
            assert_eq!(cap, (256, 320));
        }
        let large = inventory_capacity(Some(cap), (681, 960));
        assert_eq!(large, (704, 960));
        assert_eq!(inventory_capacity(Some(large), (219, 309)), (256, 320));
    }
}

#[cfg(test)]
#[test]
fn rebuilding_a_pose_reuses_capacity_without_carrying_hidden_layers() {
    use super::mesh::{Camera, Pose, write_vertices};
    let session = Arc::new(NativeMeshSession::default());
    let mut mesh = session.take_vertices();
    let camera = Camera::Inventory(Pose::REST);
    write_vertices(false, true, camera, 0.71, &mut mesh);
    let reference = mesh.clone();
    let pointer = mesh.as_ptr();
    write_vertices(true, false, camera, 0.71, &mut mesh);
    assert_eq!(mesh.len(), 216);
    write_vertices(false, true, camera, 0.71, &mut mesh);
    assert_eq!(pointer, mesh.as_ptr());
    assert!(bytemuck::cast_slice::<_, u8>(&mesh) == bytemuck::cast_slice::<_, u8>(&reference));
}
