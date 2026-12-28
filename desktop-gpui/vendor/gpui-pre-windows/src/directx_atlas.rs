// Modified by YLMCL from gpui-pre-windows 0.3.15; see YLMCL-NOTES.md and LICENSE-APACHE.

use etagere::BucketedAtlasAllocator;
use std::sync::atomic::{AtomicU64, Ordering};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::*,
};

use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTextureList,
    AtlasTile, Bounds, DevicePixels, PlatformAtlas, Point, Size,
};

const SMALL_PAGE_EDGE: i32 = 512;
const SHARED_PAGE_EDGE: i32 = 1024;
// D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION
const MAX_TEXTURE_EDGE: i32 = 16_384;

pub(crate) struct DirectXAtlas {
    state: Mutex<AtlasState<DirectXAtlasTextures>>,
    released: AtomicU64,
}

struct DirectXAtlasTextures {
    device: ID3D11Device,
    device_context: ID3D11DeviceContext,
    monochrome_textures: AtlasTextureList<DirectXAtlasTexture>,
    polychrome_textures: AtlasTextureList<DirectXAtlasTexture>,
    subpixel_textures: AtlasTextureList<DirectXAtlasTexture>,
    // Only count whole texture pages that lose their last tile in a cold batch.
    retiring_bytes: Option<u64>,
}

struct DirectXAtlasTexture {
    id: AtlasTextureId,
    bytes_per_pixel: u32,
    allocator: BucketedAtlasAllocator,
    texture: ID3D11Texture2D,
    view: [Option<ID3D11ShaderResourceView>; 1],
    live_atlas_keys: u32,
}

impl DirectXAtlas {
    pub(crate) fn new(device: &ID3D11Device, device_context: &ID3D11DeviceContext) -> Self {
        let state = AtlasState::new(DirectXAtlasTextures {
            device: device.clone(),
            device_context: device_context.clone(),
            monochrome_textures: Default::default(),
            polychrome_textures: Default::default(),
            subpixel_textures: Default::default(),
            retiring_bytes: None,
        });
        DirectXAtlas { state: Mutex::new(state), released: AtomicU64::new(0) }
    }

    // Observe actual page releases, never a count of individual icons.
    pub(crate) fn take_released_bytes(&self) -> u64 {
        if self.released.load(Ordering::Relaxed) == 0 {
            return 0;
        }
        self.released.swap(0, Ordering::Relaxed)
    }

    /// Returns the view backing `id`, or `None` once every tile in it has been
    /// removed. A scene can still reference such a texture when a cached view
    /// replays a paint from before the image was dropped, so callers must skip
    /// those sprites rather than assume the texture exists.
    pub(crate) fn get_texture_view(
        &self,
        id: AtlasTextureId,
    ) -> Option<[Option<ID3D11ShaderResourceView>; 1]> {
        let lock = self.state.lock();
        let texture = lock.backend.texture(id)?;
        Some(texture.view.clone())
    }

    pub(crate) fn handle_device_lost(
        &self,
        device: &ID3D11Device,
        device_context: &ID3D11DeviceContext,
    ) {
        let mut lock = self.state.lock();
        self.released.store(0, Ordering::Relaxed);
        lock.clear(|textures| {
            textures.device = device.clone();
            textures.device_context = device_context.clone();
            textures.monochrome_textures = AtlasTextureList::default();
            textures.polychrome_textures = AtlasTextureList::default();
            textures.subpixel_textures = AtlasTextureList::default();
        });
    }
}

impl PlatformAtlas for DirectXAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> anyhow::Result<
            Option<(Size<DevicePixels>, std::borrow::Cow<'a, [u8]>)>,
        >,
    ) -> anyhow::Result<Option<AtlasTile>> {
        self.state.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        let mut atlas = self.state.lock();
        atlas.backend.retiring_bytes = Some(0);
        atlas.remove(key);
        if let Some(bytes) = atlas.backend.retiring_bytes.take().filter(|&n| n > 0) {
            self.released.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    fn retire_images(&self, keys: &[AtlasKey]) {
        let mut atlas = self.state.lock();
        atlas.backend.retiring_bytes = Some(0);
        for key in keys {
            atlas.remove(key);
        }
        // Flush alone can leave the driver holding the backing allocations.
        // Trim once after a substantial eviction, never in the draw/scroll
        // loop. Four full 1024² BGRA pages justify the cost on the next draw.
        use windows::{Win32::Graphics::Dxgi::IDXGIDevice3, core::Interface as _};
        if atlas.backend.retiring_bytes.take().unwrap_or(0) >= 16 * 1024 * 1024
            && let Ok(device) = atlas.backend.device.cast::<IDXGIDevice3>()
        {
            // SAFETY: between frames on the owning thread, with the atlas
            // locked. No state is cleared and all live views remain valid.
            unsafe { device.Trim() };
        }
    }
}

impl AtlasBackend for DirectXAtlasTextures {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> anyhow::Result<AtlasTile> {
        let tile = self
            .allocate(size, kind)
            .ok_or_else(|| anyhow::anyhow!("failed to allocate"))?;
        let texture = self
            .texture(tile.texture_id)
            .ok_or_else(|| anyhow::anyhow!("allocated tile refers to a missing texture"))?;
        texture.upload(&self.device_context, tile.bounds, bytes);
        Ok(tile)
    }

    fn remove(&mut self, tile: AtlasTile) {
        let id = tile.texture_id;

        let textures = self.texture_list_mut(id.kind);

        let Some(texture_slot) = textures.textures.get_mut(id.index as usize) else {
            return;
        };

        if let Some(mut texture) = texture_slot.take() {
            texture.allocator.deallocate(tile.tile_id.into());
            texture.decrement_ref_count();
            if texture.is_unreferenced() {
                textures.free_list.push(texture.id.index as usize);
                if let Some(bytes) = self.retiring_bytes.as_mut() {
                    let size = texture.allocator.size();
                    *bytes += size.width as u64 * size.height as u64 * u64::from(texture.bytes_per_pixel);
                }
                // Hidden replay has no swap-chain Present to drain deferred
                // destructions. Submit only on retirement of a dedicated
                // texture, never on every glyph, animation frame or draw.
                #[cfg(feature = "test-support")]
                if !fits_shared_page(texture.allocator.size()) {
                    drop(texture);
                    // SAFETY: the owning atlas lock serializes access to the
                    // same live immediate context that performed the upload.
                    unsafe { self.device_context.Flush() };
                }
            } else {
                *texture_slot = Some(texture);
            }
        }
    }
}

impl DirectXAtlasTextures {
    fn texture_list_mut(
        &mut self,
        kind: AtlasTextureKind,
    ) -> &mut AtlasTextureList<DirectXAtlasTexture> {
        match kind {
            AtlasTextureKind::Monochrome => &mut self.monochrome_textures,
            AtlasTextureKind::Polychrome => &mut self.polychrome_textures,
            AtlasTextureKind::Subpixel => &mut self.subpixel_textures,
        }
    }

    fn allocate(
        &mut self,
        size: Size<DevicePixels>,
        texture_kind: AtlasTextureKind,
    ) -> Option<AtlasTile> {
        let extent = device_size_to_etagere(size);
        if extent.is_empty() || extent.width.max(extent.height) > MAX_TEXTURE_EDGE {
            return None;
        }

        // Large items take a texture of their own at the exact extent. They
        // must not raise the starting size of the independent shared pools.
        let mut shared_page_in_use = false;
        if fits_shared_page(extent) {
            for texture in self
                .texture_list_mut(texture_kind)
                .iter_mut()
                .rev()
                .filter(|texture| fits_shared_page(texture.allocator.size()))
            {
                shared_page_in_use = true;
                if let Some(tile) = texture.allocate(size) {
                    return Some(tile);
                }
            }
        }

        let texture = self.push_texture(page_size(size, shared_page_in_use), texture_kind)?;
        texture.allocate(size)
    }

    fn push_texture(
        &mut self,
        size: Size<DevicePixels>,
        kind: AtlasTextureKind,
    ) -> Option<&mut DirectXAtlasTexture> {
        let pixel_format;
        let bind_flag;
        let bytes_per_pixel;
        match kind {
            AtlasTextureKind::Monochrome => {
                pixel_format = DXGI_FORMAT_R8_UNORM;
                bind_flag = D3D11_BIND_SHADER_RESOURCE;
                bytes_per_pixel = 1;
            }
            AtlasTextureKind::Polychrome => {
                pixel_format = DXGI_FORMAT_B8G8R8A8_UNORM;
                bind_flag = D3D11_BIND_SHADER_RESOURCE;
                bytes_per_pixel = 4;
            }
            AtlasTextureKind::Subpixel => {
                pixel_format = DXGI_FORMAT_R8G8B8A8_UNORM;
                bind_flag = D3D11_BIND_SHADER_RESOURCE;
                bytes_per_pixel = 4;
            }
        }
        let texture_desc = D3D11_TEXTURE2D_DESC {
            Width: size.width.0 as u32,
            Height: size.height.0 as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: pixel_format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind_flag.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture: Option<ID3D11Texture2D> = None;
        unsafe {
            // This only returns None if the device is lost, which we will recreate later.
            // So it's ok to return None here.
            self.device
                .CreateTexture2D(&texture_desc, None, Some(&mut texture))
                .ok()?;
        }
        let texture = texture.unwrap();

        let view = unsafe {
            let mut view = None;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut view))
                .ok()?;
            [view]
        };
        let texture_list = self.texture_list_mut(kind);
        let index = texture_list.free_list.pop();
        let atlas_texture = DirectXAtlasTexture {
            id: AtlasTextureId {
                index: index.unwrap_or(texture_list.textures.len()) as u32,
                kind,
            },
            bytes_per_pixel,
            allocator: etagere::BucketedAtlasAllocator::new(device_size_to_etagere(size)),
            texture,
            view,
            live_atlas_keys: 0,
        };
        if let Some(ix) = index {
            texture_list.textures[ix] = Some(atlas_texture);
            texture_list.textures.get_mut(ix).unwrap().as_mut()
        } else {
            texture_list.textures.push(Some(atlas_texture));
            texture_list.textures.last_mut().unwrap().as_mut()
        }
    }

    fn texture(&self, id: AtlasTextureId) -> Option<&DirectXAtlasTexture> {
        let textures = match id.kind {
            AtlasTextureKind::Monochrome => &self.monochrome_textures,
            AtlasTextureKind::Polychrome => &self.polychrome_textures,
            AtlasTextureKind::Subpixel => &self.subpixel_textures,
        };
        textures.textures.get(id.index as usize)?.as_ref()
    }
}

fn fits_shared_page(extent: etagere::Size) -> bool {
    extent.width.max(extent.height) <= SHARED_PAGE_EDGE
}

fn page_size(request: Size<DevicePixels>, shared_page_in_use: bool) -> Size<DevicePixels> {
    let extent = device_size_to_etagere(request);
    if !fits_shared_page(extent) {
        return request;
    }
    // Once a pool needs a second page, amortize subsequent allocations.
    // Never move tiles already referenced by a rendered scene.
    let edge = if shared_page_in_use || extent.width.max(extent.height) > SMALL_PAGE_EDGE {
        SHARED_PAGE_EDGE
    } else {
        SMALL_PAGE_EDGE
    };
    gpui::size(DevicePixels(edge), DevicePixels(edge))
}

impl DirectXAtlasTexture {
    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let allocation = self.allocator.allocate(device_size_to_etagere(size))?;
        let tile = AtlasTile {
            texture_id: self.id,
            tile_id: allocation.id.into(),
            bounds: Bounds {
                origin: etagere_point_to_device(allocation.rectangle.min),
                size,
            },
            padding: 0,
        };
        self.live_atlas_keys += 1;
        Some(tile)
    }

    fn upload(
        &self,
        device_context: &ID3D11DeviceContext,
        bounds: Bounds<DevicePixels>,
        bytes: &[u8],
    ) {
        // `UpdateSubresource` reads `row_pitch * height` bytes from `bytes` based on the
        // `D3D11_BOX` below. If the caller hands us a slice shorter than that, the driver would
        // over-read past the end of the source buffer (potentially by multiple megabytes), so bail
        // out instead. This is a first-insert path rather than a per-frame one, so the check is
        // effectively free.
        let row_bytes = bounds.size.width.to_bytes(self.bytes_per_pixel as u8) as usize;
        let expected = row_bytes * bounds.size.height.0.max(0) as usize;
        if bytes.len() < expected {
            log::error!(
                "DirectXAtlasTexture::upload: source slice is {} bytes but the {}x{} region \
                 requires {} bytes; skipping upload to avoid a driver over-read",
                bytes.len(),
                bounds.size.width.0,
                bounds.size.height.0,
                expected,
            );
            return;
        }
        unsafe {
            device_context.UpdateSubresource(
                &self.texture,
                0,
                Some(&D3D11_BOX {
                    left: bounds.left().0 as u32,
                    top: bounds.top().0 as u32,
                    front: 0,
                    right: bounds.right().0 as u32,
                    bottom: bounds.bottom().0 as u32,
                    back: 1,
                }),
                bytes.as_ptr() as _,
                bounds.size.width.to_bytes(self.bytes_per_pixel as u8),
                0,
            );
        }
    }

    fn decrement_ref_count(&mut self) {
        self.live_atlas_keys -= 1;
    }

    fn is_unreferenced(&mut self) -> bool {
        self.live_atlas_keys == 0
    }
}

fn device_size_to_etagere(size: Size<DevicePixels>) -> etagere::Size {
    etagere::Size::new(size.width.into(), size.height.into())
}

fn etagere_point_to_device(value: etagere::Point) -> Point<DevicePixels> {
    Point {
        x: DevicePixels::from(value.x),
        y: DevicePixels::from(value.y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ImageId, RenderImageParams};
    use std::borrow::Cow;
    use windows::Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice},
        },
    };

    fn create_atlas() -> Option<DirectXAtlas> {
        let mut device: Option<ID3D11Device> = None;
        let mut device_context: Option<ID3D11DeviceContext> = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut device_context),
            )
        }
        .ok()?;
        Some(DirectXAtlas::new(&device?, &device_context?))
    }

    fn make_image_key(image_id: usize) -> AtlasKey {
        AtlasKey::Image(RenderImageParams {
            image_id: ImageId(image_id),
            frame_index: 0,
        })
    }

    fn insert_tile(atlas: &DirectXAtlas, key: AtlasKey, size: Size<DevicePixels>) -> AtlasTile {
        atlas
            .get_or_insert_with(key, &mut || {
                let byte_count = (size.width.0 as usize) * (size.height.0 as usize) * 4;
                Ok(Some((size, Cow::Owned(vec![0u8; byte_count]))))
            })
            .expect("allocation should succeed")
            .expect("callback returns Some")
    }

    fn size_px(width: i32, height: i32) -> Size<DevicePixels> {
        gpui::size(DevicePixels(width), DevicePixels(height))
    }

    fn texture_size(atlas: &DirectXAtlas, tile: AtlasTile) -> (u32, u32) {
        let state = atlas.state.lock();
        let texture = &state.backend.texture(tile.texture_id).unwrap().texture;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        (desc.Width, desc.Height)
    }

    #[test]
    fn page_policy_distinguishes_cold_shared_busy_shared_and_large_items() {
        assert_eq!(page_size(size_px(512, 32), false), size_px(512, 512));
        assert_eq!(page_size(size_px(64, 64), true), size_px(1024, 1024));
        assert_eq!(page_size(size_px(513, 32), false), size_px(1024, 1024));
        assert_eq!(page_size(size_px(1800, 600), false), size_px(1800, 600));
        assert_eq!(page_size(size_px(48, 1800), true), size_px(48, 1800));
    }

    #[test]
    fn shared_pages_grow_without_moving_live_tiles() {
        let atlas = create_atlas().expect("Windows D3D11 WARP");
        let key = make_image_key(1);
        let first = insert_tile(&atlas, key.clone(), size_px(300, 300));
        let second = insert_tile(&atlas, make_image_key(2), size_px(300, 300));
        assert_ne!(first.texture_id, second.texture_id);
        assert_eq!(texture_size(&atlas, first), (512, 512));
        assert_eq!(texture_size(&atlas, second), (1024, 1024));
        let first_again = atlas
            .get_or_insert_with(key, &mut || panic!("resident tile must not be rebuilt"))
            .unwrap();
        assert_eq!(first_again, Some(first));
    }

    #[test]
    fn large_image_does_not_pad_or_warm_the_shared_pool() {
        let atlas = create_atlas().expect("Windows D3D11 WARP");
        let key = make_image_key(1);
        let large = insert_tile(&atlas, key.clone(), size_px(1800, 600));
        let small = insert_tile(&atlas, make_image_key(2), size_px(64, 64));
        assert_eq!(texture_size(&atlas, large), (1800, 600));
        assert_eq!(texture_size(&atlas, small), (512, 512));
        assert_ne!(large.texture_id, small.texture_id);
        atlas.remove(&key);
        assert!(atlas.get_texture_view(large.texture_id).is_none());
        assert!(atlas.get_texture_view(small.texture_id).is_some());
    }

    #[test]
    fn test_remove_deallocates_tile_space_for_reuse() {
        let Some(atlas) = create_atlas() else {
            return;
        };

        let small = Size {
            width: DevicePixels(64),
            height: DevicePixels(64),
        };
        let big = size_px(300, 300);

        let keeper_key = make_image_key(1);
        let big_key_a = make_image_key(2);
        let big_key_b = make_image_key(3);

        let keeper_tile = insert_tile(&atlas, keeper_key, small);
        let tile_a = insert_tile(&atlas, big_key_a.clone(), big);
        assert_eq!(keeper_tile.texture_id, tile_a.texture_id);

        atlas.remove(&big_key_a);

        let tile_b = insert_tile(&atlas, big_key_b, big);
        assert_eq!(tile_b.texture_id, keeper_tile.texture_id);
    }
}
