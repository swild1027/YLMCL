use gpui_kit::{AssetSource, Result, SharedString, assets};
use std::borrow::Cow;
assets::icon_assets!(
    ProductIcons,
    [
        Shirt,
        Moon,
        Sun,
        Monitor,
        Gamepad2,
        Coffee,
        Users,
        Camera,
        Archive,
        ArrowLeft,
        ArrowRight,
        ArrowUpRight,
        Trash,
        Server,
        Puzzle,
        LayoutDashboard,
        FolderOpen,
        Play,
        Square,
        Terminal,
        Download,
        Box,
        Settings2,
        RefreshCw,
        PackagePlus,
        Package,
        Wrench,
        UserRound,
        SlidersHorizontal,
        Layers,
        Plus,
        Check,
        Search,
        ChevronRight,
        CircleQuestionMark,
        BookOpen,
        ArchiveRestore,
        Map,
        Activity,
        NotebookPen,
        FolderSearch,
        FolderInput,
        Info,
        HardDrive,
        TriangleAlert,
        Clock,
        Compass,
        CloudDownload,
        FileText,
        ShieldCheck,
        Cpu,
        Palette,
        Hammer,
        Ellipsis,
        Pencil,
        Bell,
        Heart,
        Waypoints,
        Folder,
        RotateCcw
    ]
);
/// The small built-in render is owned by the surface that may paint it.
/// Decode the full WebP through GPUI and retire both with the visible scene.
pub(crate) type SkyPreview =
    std::sync::Arc<std::sync::OnceLock<std::sync::Arc<gpui_kit::RenderImage>>>;

pub(crate) fn first_sky(
    preview: &SkyPreview,
    bytes: &'static [u8; 384 * 128 * 4],
) -> std::sync::Arc<gpui_kit::RenderImage> {
    preview
        .get_or_init(|| {
            let rgba = image::RgbaImage::from_raw(384, 128, bytes.to_vec())
                .expect("fixed first-paint dimensions");
            std::sync::Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(rgba)]))
        })
        .clone()
}

/// Only add the launcher glyphs used in addition to the Kit's behavior icons.
pub struct Art;
impl AssetSource for Art {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ProductIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => assets::Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = assets::Assets.list(path)?;
        all.extend(ProductIcons.list(path)?);
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// Small, original landscape illustrations for games without an explicit
/// cover. The deterministic choice is decorative. Never use it as identity,
/// or infer a world, biome, installed loader or server from it.
pub(crate) fn landmark(instance_id: &str) -> std::sync::Arc<gpui_kit::Image> {
    island(landmark_index(instance_id))
}

fn landmark_index(instance_id: &str) -> usize {
    let code = instance_id.bytes().fold(0_u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    code as usize % 6
}

/// Distinguish adjacent automatic covers while keeping the same allocation
/// on a refresh or in the server's list of installed clients. Filtering and
/// selection never assign the pictures. Explicit covers are untouched.
pub(crate) fn landmarks<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let entries = ids.enumerate().collect::<Vec<_>>();
    let mut result = vec![0; entries.len()];
    let mut used = [false; 6];
    for (index, id) in entries {
        if index % 6 == 0 {
            used.fill(false);
        }
        let mut choice = landmark_index(id);
        while used[choice] {
            choice = (choice + 1) % 6;
        }
        used[choice] = true;
        result[index] = choice;
    }
    result
}
pub(crate) fn island(index: usize) -> std::sync::Arc<gpui_kit::Image> {
    use gpui_kit::{Image, ImageFormat};
    use std::sync::{Arc, OnceLock};
    static IMAGES: [OnceLock<Arc<Image>>; 6] = [const { OnceLock::new() }; 6];
    let scenes: [&[u8]; 6] = [
        include_bytes!("../assets/grove.webp"),
        include_bytes!("../assets/glacier.webp"),
        include_bytes!("../assets/blossom.webp"),
        include_bytes!("../assets/mesa.webp"),
        include_bytes!("../assets/forge.webp"),
        include_bytes!("../assets/amethyst.webp"),
    ];
    let i = index % scenes.len();
    IMAGES[i]
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Webp, scenes[i].to_vec())))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_ids_with_the_same_slot_get_separate_automatic_art() {
        let same = (0..1000)
            .map(|k| format!("instance-{k}"))
            .filter(|id| landmark_index(id) == 0)
            .take(7)
            .collect::<Vec<_>>();
        let picks = landmarks(same.iter().map(String::as_str));
        assert_eq!(picks, [0, 1, 2, 3, 4, 5, 0]);
        assert_eq!(picks, landmarks(same.iter().map(String::as_str)));
        assert!(landmarks(std::iter::empty()).is_empty());
    }
}
