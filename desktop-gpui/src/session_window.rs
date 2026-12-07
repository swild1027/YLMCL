//! Window resources can be released without owning (or ending) the game.
use super::Desktop;
use gpui_kit::*;

#[derive(Default)]
pub struct Parked(
    Option<(Entity<Desktop>, WindowBounds)>,
    Option<AnyWindowHandle>,
);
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
fn minimized(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    HasWindowHandle::window_handle(window).is_ok_and(|h|matches!(h.as_raw(),RawWindowHandle::Win32(h) if ylmcl_desktop_host::pointer::is_minimized(h.hwnd.get())))
}
#[cfg(windows)]
pub fn on_game_window(
    pid: u32,
    policy: super::LaunchWindow,
    view: Entity<Desktop>,
    handle: AnyWindowHandle,
    cx: &mut App,
) {
    if !ylmcl_desktop_host::game_window_visible(pid) {
        return;
    }
    if matches!(policy, super::LaunchWindow::KeepOpen) {
        return;
    }
    if let Err(e) = handle.update(cx, |_, window, cx| {
        if matches!(policy, super::LaunchWindow::MinimizeWhenReady) {
            if !minimized(window) {
                window.minimize_window();
                cx.global_mut::<Parked>().1 = Some(handle);
            }
            return;
        }
        view.update(cx, |v, cx| {
            if let Some(op) = &v.operator {
                op.update(cx, |s, cx| s.leave(cx));
            }
            if let Some(im) = v.sidebar_poster.take() {
                super::portrait::retire_image(im, cx)
            }
            v.portrait.update(cx, |p, cx| {
                if p.wardrobe {
                    p.close_wardrobe(cx)
                }
                p.set_visible(false, cx)
            });
        });
        cx.global_mut::<Parked>().0 = Some((view, window.window_bounds()));
        window.remove_window();
    }) {
        ylmcl_storage::diagnostic!("无法收起启动器：{e}");
    }
}
pub fn restore(cx: &mut App) {
    if let Some(handle) = cx.global_mut::<Parked>().1.take() {
        let _ = handle.update(cx, |_, window, _| {
            #[cfg(windows)]
            if minimized(window) {
                window.activate_window()
            }
        });
        return;
    }
    let Some((view, bounds)) = cx.global_mut::<Parked>().0.take() else {
        return;
    };
    match open_window(options(bounds), cx, move |window, cx| {
        view.update(cx, |v, cx| {
            v.window = window.window_handle();
            v.bind_window_observers(window, cx);
            if let Some(s) = &v.settings_page {
                s.update(cx, |s, cx| s.rebind(cx));
                v.chrome.update(cx, |s, cx| s.prepare(window, cx));
            }
            if let Some(j) = &v.java {
                j.update(cx, |j, _| j.rebind(window))
            }
            if let Some(d) = &v.diagnostics {
                d.update(cx, |d, cx| {
                    d.rebind(window, cx);
                    if v.page == super::Page::Diagnostics {
                        d.refresh(cx)
                    }
                })
            }
            if let Some(m) = &v.manager {
                m.update(cx, |m, cx| m.rebind(window, cx))
            }

            if v.page == super::Page::Operator
                && let Some(op) = &v.operator
            {
                op.update(cx, |s, cx| s.enter(window, cx));
            }
            if v.page == super::Page::Catalog
                && let Some(catalog) = &v.catalog
            {
                catalog.update(cx, |v, cx| v.enter(window, cx));
            }
            let show = v.page != super::Page::Operator;
            if show && window.focused(cx).is_none() {
                v.player_focus.focus(window, cx);
            }
            v.portrait.update(cx, |p, cx| {
                p.bind_window(window, cx);
                p.set_visible(show, cx)
            });
        });
        view
    }) {
        Ok(_) => cx.activate(true),
        Err(e) => {
            ylmcl_storage::diagnostic!("无法重建启动器窗口：{e}");
            cx.quit();
        }
    }
}
