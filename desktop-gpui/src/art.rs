use gpui_kit::{AssetSource, Result, SharedString, assets};
use std::borrow::Cow;
assets::icon_assets!(
    ProductIcons,
    [
        Moon,
        Sun,
        Monitor,
        Gamepad2,
        Coffee,
        Users,
        Archive,
        ArrowLeft,
        ArrowRight,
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
        Plus,
        Check,
        Search,
        ChevronRight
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

pub fn rail_item(
    id: &'static str,
    label: &'static str,
    glyph: assets::IconName,
    selected: bool,
    stripe: bool,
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
        .h(px(40.))
        .p_0()
        .when(selected, |b| b.bg(cx.theme().accent))
        .child(
            div()
                .size_full()
                .pl_3()
                .flex()
                .items_center()
                .gap_2()
                .when(selected && stripe, |b| {
                    b.border_l_2().border_color(cx.theme().primary)
                })
                .child(Icon::from(glyph).text_color(if selected {
                    cx.theme().primary
                } else {
                    cx.theme().muted_foreground
                }))
                .child(
                    div()
                        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .text_color(if selected {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(label),
                ),
        )
}
