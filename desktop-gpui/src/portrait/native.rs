use super::native_mesh::{
    MeshSources, NativeMeshFrame, NativeMeshSession, NativeMeshVertex, RgbaSource,
};
use std::sync::Arc;

use super::{font::nameplate, gpu::FrameSpec, mesh::vertices, skin::Skin};

pub fn enabled() -> bool {
    std::env::var_os("YLMCL_WARDROBE_BACKEND").is_some_and(|mode| mode == "native")
}

pub struct Preview {
    session: Arc<NativeMeshSession>,
    inputs: Option<(Arc<Skin>, Arc<MeshSources>)>,
    frame: Option<Arc<NativeMeshFrame>>,
}
impl Preview {
    pub fn new(session: Arc<NativeMeshSession>) -> Self {
        Self {
            session,
            inputs: None,
            frame: None,
        }
    }
    pub fn owns(&self, session: &Arc<NativeMeshSession>) -> bool {
        Arc::ptr_eq(&self.session, session)
    }
    pub fn frame(&self) -> Option<Arc<NativeMeshFrame>> {
        self.frame.clone()
    }
    pub fn failed(&self) -> bool {
        self.session.failed()
    }
    pub fn prepare(&mut self, skin: Arc<Skin>, spec: FrameSpec) {
        if self
            .inputs
            .as_ref()
            .is_none_or(|(old, _)| !Arc::ptr_eq(&skin, old))
        {
            let tag = nameplate(&skin.name);
            let rgba = |p: &image::RgbaImage| RgbaSource {
                width: p.width(),
                height: p.height(),
                rgba: p.as_raw().clone(),
            };
            self.inputs = Some((
                skin.clone(),
                Arc::new(MeshSources {
                    skin: rgba(&skin.pixels),
                    nameplate: rgba(&tag),
                }),
            ));
        }
        let sources = self.inputs.as_ref().unwrap().1.clone();
        let aspect = spec.width as f32 / spec.height as f32;
        let mut mesh = vertices(skin.slim, spec.layers, spec.camera, aspect);
        let body = mesh.len() as u32;
        mesh.extend(spec.camera.label(sources.nameplate.width as f32, aspect));
        let vertices = mesh
            .into_iter()
            .map(|v| {
                let [x, y, z, w] = v.clip;
                let [u, k] = v.uv;
                let [r, g, b, a] = v.tint;
                NativeMeshVertex([x, y, z, w, u, k, r, g, b, a])
            })
            .collect();
        self.frame = Some(Arc::new(NativeMeshFrame {
            session: self.session.clone(),
            sources,
            vertices,
            body,
            width: spec.width,
            height: spec.height,
        }));
    }
}
