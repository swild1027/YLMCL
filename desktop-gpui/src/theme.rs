//! Both shells consume the same theme definitions. The operator's slate and
//! copper stay independent of the player biome, but follow its day/night mode.
use crate::{
    Page,
    preferences::{ColorMode, Preferences},
};
use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    surface: u32,
    hover: u32,
    raised: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    ink: u32,
    danger: u32,
    rail: Option<u32>,
}
include!(concat!(env!("OUT_DIR"), "/product_palette.rs"));
#[derive(Clone, Copy, PartialEq)]
struct Applied {
    operator: bool,
    light: bool,
    biome: usize,
}
impl Global for Applied {}
fn mix(a: u32, b: u32, b_fraction: f32) -> u32 {
    let mut c = 0;
    for shift in [0, 8, 16] {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        c |= ((x + (y - x) * b_fraction).round() as u32) << shift;
    }
    c
}
impl Applied {
    fn palette(&self) -> Palette {
        if self.operator {
            OPERATOR[self.light as usize]
        } else {
            PLAYER[self.light as usize][self.biome]
        }
    }
}
/// Inset paper from reading.css, used underneath the default identity and empty lists.
pub(crate) fn paper(cx: &App) -> Hsla {
    let p = cx.global::<Applied>().palette();
    rgb(mix(p.bg, p.surface, 0.73)).into()
}
pub(crate) fn install(page: Page, cx: &mut App) {
    let prefs = *cx.global::<Preferences>();
    let light = match prefs.color {
        ColorMode::Light => true,
        ColorMode::Dark => false,
        ColorMode::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        ),
    };
    let current = Applied {
        operator: page == Page::Operator,
        light,
        biome: prefs.biome as usize,
    };
    if cx.try_global::<Applied>() == Some(&current) {
        return;
    }
    cx.set_global(current);
    let p = current.palette();
    Theme::change(
        if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    Theme::update(cx, |t| {
        t.background = rgb(p.bg).into();
        t.secondary = rgb(p.surface).into();
        t.sidebar = rgb(p.rail.unwrap_or(mix(p.bg, p.surface, 0.88))).into();
        t.foreground = rgb(p.text).into();
        t.secondary_foreground = t.foreground;
        t.muted = rgb(p.raised).into();
        t.muted_foreground = rgb(p.muted).into();
        t.border = rgb(p.border).into();
        t.primary = rgb(p.accent).into();
        t.primary_foreground = rgb(p.ink).into();
        // Range controls share the same biome ink as the active choices.
        // A stock black thumb vanishes on the dark track before hover.
        t.tokens.slider_bar = t.primary.into();
        t.tokens.slider_thumb = t.primary.into();
        t.accent = rgb(if current.operator {
            p.hover
        } else {
            mix(p.hover, p.accent, 0.07)
        })
        .into();
        t.accent_foreground = t.foreground;
        // In scrolling panels the stock outer band is clipped along the
        // top and leading edges. Keep the component's in-bounds focus line
        // (and input border) for both workspaces.
        t.focus_ring = false;
        t.ring = t.primary;
        t.danger = rgb(p.danger).into();
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = rgb(mix(
            p.accent,
            if current.light { 0 } else { 0xffffff },
            0.14,
        ))
        .into();
        t.button_primary_active =
            rgb(mix(p.accent, 0, if current.light { 0.22 } else { 0.10 })).into();
        t.button = t.secondary;
        t.button_hover = rgb(p.hover).into();
        t.button_active = t.accent;
        t.button_foreground = t.foreground;
        t.popover = t.secondary;
        t.popover_foreground = t.foreground;
        t.list_hover = t.button_hover;
        t.list_active = t.accent;
        t.input = t.border;
        t.font_family = "Segoe UI Variable Text".into();
        // GPUI scales controls and text_sm from rem. This keeps regular control
        // labels near 14 logical pixels without enlarging page headings or hit boxes.
        t.font_size = px(15.5);
        t.radius = px(8.);
        t.title_bar = if current.operator {
            t.sidebar
        } else {
            t.background
        };
        t.motion.duration_fast = std::time::Duration::from_millis(140);
        t.motion.duration_normal = std::time::Duration::from_millis(180);
        t.motion.easing_enter =
            base::Easing::cubic_bezier(0.2, 0.75, 0.25, 1.).expect("product dialog easing");
        t.motion.distance_short = rems(0.5);
        t.overlay = black().opacity(if light { 0.43 } else { 0.62 });
    });
    cx.refresh_windows()
}
