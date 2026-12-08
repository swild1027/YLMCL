//! On Windows the public GPUI surface API cannot sample an external GPU texture.
//! Render only changed poses off-thread, reuse GPU allocations, and read back
//! the small BGRA preview. The parent window owns composition and hit testing.
use super::{
    mesh::{Camera, Vertex, vertices},
    skin::Skin,
};
use gpui_kit::RenderImage;
use std::{sync::Arc, time::Duration};
use wgpu as w;

const COLOR: w::TextureFormat = w::TextureFormat::Bgra8Unorm;
const DEPTH: w::TextureFormat = w::TextureFormat::Depth32Float;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSpec {
    pub width: u32,
    pub height: u32,
    pub camera: Camera,
    pub layers: bool,
}
struct Target {
    size: w::Extent3d,
    color: w::Texture,
    color_view: w::TextureView,
    depth: w::TextureView,
    staging: w::Buffer,
    stride: u32,
}
fn texture(
    device: &w::Device,
    label: &str,
    size: w::Extent3d,
    format: w::TextureFormat,
    usage: w::TextureUsages,
) -> w::Texture {
    device.create_texture(&w::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
impl Target {
    fn new(device: &w::Device, width: u32, height: u32) -> Self {
        let size = w::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let color = texture(
            device,
            "Portrait color",
            size,
            COLOR,
            w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            device,
            "Portrait depth",
            size,
            DEPTH,
            w::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let stride = (width * 4).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = device.create_buffer(&w::BufferDescriptor {
            label: Some("Portrait readback"),
            size: u64::from(stride) * u64::from(height),
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let color_view = color.create_view(&Default::default());
        Self {
            size,
            color,
            color_view,
            depth,
            staging,
            stride,
        }
    }
}

pub struct Renderer {
    device: w::Device,
    queue: w::Queue,
    pipeline: w::RenderPipeline,
    see_through: w::RenderPipeline,
    vertex: w::Buffer,
    source: Option<(Arc<Skin>, w::BindGroup, w::BindGroup, u32)>,
    target: Option<Target>,
}
impl Renderer {
    pub async fn new() -> Result<Self, String> {
        // Do not eagerly initialize *both* graphics stacks on hybrid laptops.
        // The native Windows backend has no redistributable shader DLL dependency.
        async fn connect(backend: w::Backends) -> Result<(w::Device, w::Queue), String> {
            let mut desc = w::InstanceDescriptor::new_without_display_handle();
            desc.backends = backend;
            let inst = w::Instance::new(desc);
            let adapter = inst
                .request_adapter(&w::RequestAdapterOptions {
                    power_preference: w::PowerPreference::LowPower,
                    ..Default::default()
                })
                .await
                .map_err(|e| e.to_string())?;
            adapter
                .request_device(&w::DeviceDescriptor {
                    label: Some("YLMCL portrait"),
                    memory_hints: w::MemoryHints::MemoryUsage,
                    ..Default::default()
                })
                .await
                .map_err(|e| e.to_string())
        }
        #[cfg(windows)]
        let (device, queue) = match connect(w::Backends::DX12).await {
            Ok(pair) => pair,
            Err(dx) => connect(w::Backends::VULKAN)
                .await
                .map_err(|vk| format!("人物渲染设备：DX12: {dx}; Vulkan: {vk}"))?,
        };
        #[cfg(not(windows))]
        let (device, queue) = connect(w::Backends::PRIMARY).await?;
        let shader = device.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Vanilla player"),
            source: w::ShaderSource::Wgsl(include_str!("model.wgsl").into()),
        });
        let layout = w::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: w::VertexStepMode::Vertex,
            attributes: &w::vertex_attr_array![0=>Float32x4,1=>Float32x2,2=>Float32x4],
        };
        let bgl = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Player texture"),
            entries: &[w::BindGroupLayoutEntry {
                binding: 0,
                visibility: w::ShaderStages::FRAGMENT,
                ty: w::BindingType::Texture {
                    sample_type: w::TextureSampleType::Float { filterable: false },
                    view_dimension: w::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("Player layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let make_pipeline = |through: bool| {
            device.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some("Vanilla skin and outer layers"),
                layout: Some(&pl),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(layout.clone())],
                },
                primitive: w::PrimitiveState::default(),
                depth_stencil: Some(w::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!through),
                    depth_compare: Some(if through {
                        w::CompareFunction::Always
                    } else {
                        w::CompareFunction::Less
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format: COLOR,
                        blend: Some(w::BlendState::ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(false);
        let see_through = make_pipeline(true);
        let vertex = device.create_buffer(&w::BufferDescriptor {
            label: Some("Player geometry"),
            size: 450 * std::mem::size_of::<Vertex>() as u64,
            usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            device,
            queue,
            pipeline,
            see_through,
            vertex,
            source: None,
            target: None,
        })
    }
    pub fn render(&mut self, skin: Arc<Skin>, spec: FrameSpec) -> Result<Arc<RenderImage>, String> {
        let (width, height) = (spec.width, spec.height);
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("人物预览尺寸超过范围".into());
        }
        if self
            .source
            .as_ref()
            .is_none_or(|(s, ..)| !Arc::ptr_eq(s, &skin))
        {
            let bind = |pixels: &image::RgbaImage, label: &str| {
                let size = w::Extent3d {
                    width: pixels.width(),
                    height: pixels.height(),
                    depth_or_array_layers: 1,
                };
                let tex = texture(
                    &self.device,
                    label,
                    size,
                    w::TextureFormat::Rgba8Unorm,
                    w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                );
                self.queue.write_texture(
                    tex.as_image_copy(),
                    pixels.as_raw(),
                    w::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(size.width * 4),
                        rows_per_image: None,
                    },
                    size,
                );
                self.device.create_bind_group(&w::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.pipeline.get_bind_group_layout(0),
                    entries: &[w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(
                            &tex.create_view(&Default::default()),
                        ),
                    }],
                })
            };
            let tag = super::font::nameplate(&skin.name);
            self.source = Some((
                skin.clone(),
                bind(&skin.pixels, "Skin atlas"),
                bind(&tag, "Player name"),
                tag.width(),
            ));
        }
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.size.width != width || t.size.height != height)
        {
            // Each successful frame waits for the readback and unmaps before
            // returning. Don't keep the previous colour, depth and staging
            // allocation alive while asking the backend for the next size.
            drop(self.target.take());
            self.target = Some(Target::new(&self.device, width, height));
        }
        let t = self.target.as_ref().unwrap();
        let aspect = width as f32 / height as f32;
        let mut mesh = vertices(skin.slim, spec.layers, spec.camera, aspect);
        let body = mesh.len() as u32;
        let (_, atlas, tag, tag_width) = self.source.as_ref().unwrap();
        if matches!(spec.camera, Camera::Wardrobe { .. }) {
            mesh.extend(spec.camera.label(*tag_width as f32, aspect));
        }
        self.queue
            .write_buffer(&self.vertex, 0, bytemuck::cast_slice(&mesh));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Portrait"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &t.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.vertex.slice(..));
            pass.set_bind_group(0, atlas, &[]);
            pass.draw(0..body, 0..1);
            if mesh.len() as u32 > body {
                pass.set_bind_group(0, tag, &[]);
                pass.set_pipeline(&self.see_through);
                pass.draw(body..body + 12, 0..1);
                pass.set_pipeline(&self.pipeline);
                pass.draw(body + 12..body + 18, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            t.color.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &t.staging,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.stride),
                    rows_per_image: None,
                },
            },
            t.size,
        );
        let index = self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        t.staging.slice(..).map_async(w::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(w::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(Duration::from_secs(5)),
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(1))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = t
            .staging
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in data.chunks_exact(t.stride as usize) {
            pixels.extend_from_slice(&row[..width as usize * 4]);
        }
        drop(data);
        t.staging.unmap();
        let rgba =
            image::RgbaImage::from_raw(width, height, pixels).expect("one BGRA sample per pixel");
        Ok(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
    }
}
