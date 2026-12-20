use super::native_mesh::{MeshSources, NativeMeshFrame, NativeMeshSession};
use std::sync::Arc;

use super::{
    font::nameplate,
    gpu::FrameSpec,
    mesh::{Camera, write_vertices},
    skin::Skin,
};

pub fn enabled() -> bool {
    // The backend override belongs to this process. Don't query the
    // environment on every drag frame.
    static ENABLED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var_os("YLMCL_WARDROBE_BACKEND").is_none_or(|mode| mode == "native")
    });
    *ENABLED
}

pub struct Preview {
    session: Arc<NativeMeshSession>,
    inputs: Option<Arc<MeshSources>>,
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
        if self.inputs.as_ref().is_none_or(|old| {
            !Arc::ptr_eq(&skin, &old.skin)
                || old.nameplate.is_some() != matches!(spec.camera, Camera::Wardrobe { .. })
        }) {
            let tag = matches!(spec.camera, Camera::Wardrobe { .. }).then(|| nameplate(&skin.name));
            self.inputs = Some(Arc::new(MeshSources {
                skin,
                nameplate: tag,
            }));
        }
        let sources = self.inputs.as_ref().unwrap().clone();
        let aspect = spec.width as f32 / spec.height as f32;
        let mut mesh = self.session.take_vertices();
        write_vertices(
            sources.skin.slim,
            spec.layers,
            spec.camera,
            aspect,
            &mut mesh,
        );
        let body = mesh.len() as u32;
        if let Some(plate) = &sources.nameplate {
            spec.camera
                .append_label(plate.width() as f32, aspect, &mut mesh);
        }
        self.frame = Some(Arc::new(NativeMeshFrame {
            session: self.session.clone(),
            sources,
            vertices: mesh,
            body,
            width: spec.width,
            height: spec.height,
        }));
    }
}
