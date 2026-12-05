//! Window resources can be released without owning (or ending) the game.
use super::Desktop;
use gpui_kit::*;

#[derive(Default)]
pub struct Parked(Option<(Entity<Desktop>, WindowBounds)>);
impl Global for Parked {}

pub fn options(bounds: WindowBounds) -> WindowOptions {
    let mut options = component::TitleBar::window_options();
    options.window_bounds = Some(bounds);
    options.window_min_size = Some(size(px(900.), px(620.)));
    if let Some(bar) = &mut options.titlebar {
        bar.title = Some("YLMCL · 原生工作台".into());
    }
    options
}

pub fn init(cx: &mut App) {
    cx.set_global(Parked::default());
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() && cx.global::<Parked>().0.is_none() {
            cx.quit()
        }
    })
    .detach();
}

#[cfg(windows)]
pub fn park(pid: u32, view: Entity<Desktop>, handle: AnyWindowHandle, cx: &mut App) {
    if !ylmcl_desktop_host::game_window_visible(pid) {
        return;
    }
    if let Err(e) = handle.update(cx, |_, window, cx| {
        cx.global_mut::<Parked>().0 = Some((view, window.window_bounds()));
        window.remove_window();
    }) {
        eprintln!("无法收起启动器：{e}");
    }
}
pub fn restore(cx: &mut App) {
    let Some((view, bounds)) = cx.global_mut::<Parked>().0.take() else {
        return;
    };
    match open_window(options(bounds), cx, move |window, cx| {
        view.update(cx, |v, _| v.window = window.window_handle());
        view
    }) {
        Ok(_) => cx.activate(true),
        Err(e) => {
            eprintln!("无法重建启动器窗口：{e}");
            cx.quit();
        }
    }
}
