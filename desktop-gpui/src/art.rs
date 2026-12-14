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
        Waypoints,
        Folder,
        RotateCcw
    ]
);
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
    let code = instance_id.bytes().fold(0_u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    island(code as usize)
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

pub fn rail_item(
    id: &'static str,
    label: &'static str,
    glyph: assets::IconName,
    selected: bool,
    stripe: bool,
    hint: Option<&'static str>,
    cx: &gpui_kit::App,
) -> gpui_kit::component::button::Button {
    use gpui_kit::{
        component::{
            ActiveTheme, Icon,
            button::{Button, ButtonVariants},
        },
        prelude::FluentBuilder as _,
        *,
    };
    Button::new(id)
        .ghost()
        .accessibility_label(label)
        .w_full()
        .h(px(41.))
        .p_0()
        .when(selected, |b| b.bg(cx.theme().accent))
        .child(
            div()
                .size_full()
                .pl(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .when(selected && stripe, |b| {
                    b.border_l_2().border_color(cx.theme().primary)
                })
                .child(Icon::from(glyph).size(px(18.)).text_color(if selected {
                    cx.theme().primary
                } else {
                    cx.theme().muted_foreground
                }))
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(21.))
                        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .text_color(if selected {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(label),
                )
                .when_some(hint, |d, h| {
                    d.child(div().flex_1()).child(
                        div()
                            .pr(px(10.))
                            .text_size(px(11.5))
                            .text_color(cx.theme().muted_foreground)
                            .child(h),
                    )
                }),
        )
}
