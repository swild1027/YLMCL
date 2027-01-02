//! Window resources can be released without owning (or ending) the game.
use super::Desktop;
use gpui_kit::{component::{ActiveTheme as _, Icon, WindowExt as _}, *};

pub(super) fn notify_background_work(window: &mut Window, cx: &mut App) {
    window.push_notification(
        component::notification::Notification::new()
            .title("下载和安装不会中断")
            .message("窗口关闭后，任务仍会在后台继续。")
            .icon(Icon::new(assets::IconName::Download).text_color(cx.theme().primary)),
        cx,
    );
}

#[derive(Default)]
pub struct Parked(
    Option<(Entity<Desktop>, WindowBounds)>,
    Option<tokio::sync::oneshot::Sender<()>>,
    bool,
    bool,
);
impl Global for Parked {}

pub(super) fn title(operator: bool) -> &'static str {
    if operator { "YLMCL · 服主控制台" } else { "YLMCL · Minecraft 启动器" }
}

pub fn options(bounds: WindowBounds, operator: bool) -> WindowOptions {
    let mut options = component::TitleBar::window_options();
    options.window_bounds = Some(bounds);
    options.window_min_size = Some(size(px(900.), px(620.)));
    if let Some(bar) = &mut options.titlebar {
        bar.title = Some(title(operator).into());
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
pub(super) fn park_lists(view: &Desktop, cx: &mut App) {
    if view.page == super::Page::Resources && let Some(resources) = &view.resources {
        // Invalidate the deferred viewport before trimming the shared gallery.
        // Keep the visit, in-flight pages, edits and scroll anchor.
        resources.update(cx, |r, cx| r.park_catalogue(cx));
    }
    if let Some(t) = &view.transfers {
        t.update(cx, |t, _| t.leave());
    }
}

#[cfg(windows)]
pub fn on_game_window(
    pid: u32,
    view: Entity<Desktop>,
    handle: AnyWindowHandle,
    reopen: tokio::sync::oneshot::Sender<()>,
    cx: &mut App,
) -> bool {
    if !ylmcl_desktop_host::game_window_visible(pid) {
        return false;
    }
    let has_background_work = view.read(cx).service.background_work_is_running();
    let native = handle.update(cx, |_, window, _| {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let raw = HasWindowHandle::window_handle(window).ok()?;
        match raw.as_raw() {
            RawWindowHandle::Win32(window) => Some(window.hwnd.get()),
            _ => None,
        }
    }).ok().flatten();
    let parked_view = view.clone();
    let parked = match handle.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            if let Some(op) = &v.operator {
                op.update(cx, |s, cx| s.leave(cx));
            }
            v.cancel_idle();
            park_lists(v, cx);
            v.manage_resources(true, cx);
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
        cx.global_mut::<Parked>().1 = Some(reopen);
        cx.global_mut::<Parked>().3 = false;
        window.remove_window();
    }) {
        Ok(()) => true,
        Err(e) => {
            ylmcl_storage::diagnostic!("无法关闭启动器窗口：{e}");
            false
        }
    };
    if parked
        && has_background_work
        && let Some(native) = native
    {
        park_graphics_after_destroy(cx, parked_view, native);
    }
    parked
}

#[cfg(windows)]
fn park_graphics_after_destroy(cx: &mut App, view: Entity<Desktop>, native: isize) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindow(window: isize) -> i32;
    }
    cx.spawn(async move |cx| {
        // GPUI removes the logical window before Win32 asynchronously
        // destroys the HWND (dialogs can still be winding down).
        for _ in 0..80 {
            let waiting = cx.update(|cx| {
                let parked = cx.global::<Parked>();
                !parked.2 && parked.0.as_ref().is_some_and(|(v, _)| v.entity_id() == view.entity_id())
            });
            if !waiting { return; }
            if unsafe { IsWindow(native) } == 0 {
                let transition = cx.update(|cx| cx.request_windowing(WindowingRequest::Headless));
                if let Err(error) = transition.await {
                    ylmcl_storage::diagnostic!("暂不能释放后台图形设备：{error}");
                }
                return;
            }
            cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
        }
    }).detach();
}

pub fn restore(cx: &mut App) {
    cx.global_mut::<Parked>().1.take();
    #[cfg(windows)]
    if cx.graphical_environment().is_none() && cx.global::<Parked>().0.is_some() {
        if cx.global::<Parked>().2 { return; }
        cx.global_mut::<Parked>().2 = true;
        let transition = cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()));
        cx.spawn(async move |cx| {
            let outcome = transition.await;
            cx.update(|cx| {
                cx.global_mut::<Parked>().2 = false;
                match outcome {
                    Ok(()) => open_saved_window(cx),
                    Err(error) => {
                        cx.global_mut::<Parked>().3 = true;
                        ylmcl_storage::diagnostic!("无法恢复图形设备：{error}");
                    }
                }
            });
        }).detach();
        return;
    }
    open_saved_window(cx);
}

fn open_saved_window(cx: &mut App) {
    let Some((view, bounds)) = cx.global_mut::<Parked>().0.take() else {
        return;
    };
    let retained_view = view.clone();
    let operator = view.read(cx).page == super::Page::Operator;
    match open_window(options(bounds, operator), cx, move |window, cx| {
        view.update(cx, |v, cx| {
            v.window = window.window_handle();
            v.bind_window_observers(window, cx);
            v.manage_resources(false, cx);
            if v.page == super::Page::Transfers && let Some(t) = &v.transfers {
                t.update(cx, |t, cx| {
                    if let Some(shelf) = &v.shelf {
                        t.game_names(shelf, cx);
                    }
                    t.resume(cx)
                });
            }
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
                p.set_visible(v.page.has_portrait() && !v.account_overlay, cx)
            });
        });
        view
    }) {
        Ok(_) => {
            cx.global_mut::<Parked>().3 = false;
            cx.activate(true);
        }
        Err(e) => {
            ylmcl_storage::diagnostic!("无法重建启动器窗口：{e}");
            let parked = cx.global_mut::<Parked>();
            parked.0 = Some((retained_view, bounds));
            parked.3 = true;
        }
    }
}

#[cfg(windows)]
pub(crate) fn request_open(cx: &mut App) {
    let parked = cx.global_mut::<Parked>().1.take();
    if parked.is_some_and(|notice| notice.send(()).is_ok()) {
        restore(cx);
    } else if cx.global::<Parked>().3 {
        // Retry a failed native reattachment without discarding saved state.
        restore(cx);
    } else if let Some(handle) = cx.windows().into_iter().next() {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
}

#[cfg(windows)]
struct WorkbenchWake {
    _listener: ylmcl_session::WakeListener,
}
#[cfg(windows)]
impl Global for WorkbenchWake {}

#[cfg(windows)]
pub(crate) fn listen_for_open(
    cx: &mut App,
    wake: ylmcl_session::ProfileWake,
    send: tokio::sync::mpsc::UnboundedSender<crate::Event>,
) {
    match wake.listen(move || {
        let _ = send.send(crate::Event::OpenWorkbench);
    }) {
        Ok(listener) => cx.set_global(WorkbenchWake { _listener: listener }),
        Err(error) => ylmcl_storage::diagnostic!("无法接收启动器激活请求：{error}"),
    }
}
