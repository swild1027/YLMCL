mod addons;
mod game_files;
mod origin;
mod repair;
mod selection;
mod sharing;
pub(crate) use selection::open_selection;
mod update;

use super::{Desktop, Manage};
use crate::{file_work::FileWork, transfers::bytes};
use gpui_kit::{
    component::{
        ActiveTheme, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{ops::Range, path::PathBuf, sync::Arc};
use ylmcl_app::AppService;
use ylmcl_contract::InstanceSummary;

#[derive(Clone)]
struct Target {
    instance: InstanceSummary,
    app: Arc<AppService>,
    files: FileWork,
    desktop: WeakEntity<Desktop>,
    window: AnyWindowHandle,
}

pub(crate) fn open_sharing(
    owner: &WeakEntity<Desktop>,
    preferred: Option<String>,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(desktop) = owner.upgrade() else {
        return;
    };
    let d = desktop.read(cx);
    let Some(shelf) = d.shelf.as_ref() else {
        return;
    };
    let Some(first) = shelf
        .rows
        .iter()
        .find(|r| Some(&r.instance.id) == preferred.as_ref().or(shelf.selected.as_ref()))
        .or_else(|| shelf.rows.first())
    else {
        return;
    };
    let target = Target {
        instance: first.instance.clone(),
        app: d.service.clone(),
        files: d.files.clone(),
        desktop: owner.clone(),
        window: w.window_handle(),
    };
    let rows = shelf.rows.clone();
    let view = cx.new(|cx| sharing::Panel::with_games(target, rows, w, cx));
    show(
        view,
        "启用与管理硬链接".into(),
        sharing::Panel::committing,
        w,
        cx,
    );
}

impl Manage {
    pub(super) fn maintenance_actions(&self, cx: &Context<Self>) -> Div {
        let local_pack = self.row.instance.source.kind == ylmcl_contract::InstanceSourceKind::Local;
        crate::ui::panel(cx)
            .gap_3()
            .child(
                crate::ui::row()
                    .child(crate::ui::section("版本资料与修复"))
                    .child(crate::ui::explain(
                        "materials-guide",
                        "修复材料",
                        "启动器能用现有文件找回缺少的模组或资源。",
                        "核对不会重装整合包。修复前可检查具体文件，取得新版会创建一份独立的游戏。",
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("review-game-files").outline()
                            .label(if self.row.instance.installed{"补全游戏文件…"}else{"安装游戏文件…"})
                            .tooltip("按当前游戏版本和组件准备文件。加载器安装器可单独选用 Java 和校验值。")
                            .on_click(cx.listener(|s,_,w,cx|{
                                let title=format!("{} · 游戏文件",s.row.display_name());
                                let target=s.maintenance_target(w);
                                let panel=cx.new(|cx|game_files::Files::new(target,w,cx));
                                show(panel,title,game_files::Files::working,w,cx)
                            })),
                    )
                    .child(
                        Button::new("open-instance-addons")
                            .outline()
                            .label("附加内容")
                            .on_click(cx.listener(|s, _, w, cx| {
                                let target = s.maintenance_target(w);
                                let title = format!("{} · 附加内容", target.instance.name);
                                let view = cx.new(|cx| addons::Addons::new(target, w, cx));
                                show(view, title, addons::Addons::committing, w, cx);
                            })),
                    )
                    .child(
                        Button::new("open-material-origin")
                            .outline()
                            .label("查看文件来历")
                            .tooltip("查看版本、下载收据与本机文件的对应关系，不改动文件")
                            .on_click(cx.listener(|s, _, w, cx| {
                                let target = s.maintenance_target(w);
                                let view = cx.new(|cx| origin::Origin::new(target, w, cx));
                                show(view, "查看文件来历".into(), |_| false, w, cx);
                            })),
                    )
                    .when(cfg!(windows), |d| {
                        d.child(
                            Button::new("open-storage-sharing")
                                .outline()
                                .label("启用与管理硬链接")
                                .tooltip(
                                    "查看可共享的发行文件、影响范围和退出方式。不会自动启用共享。",
                                )
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let target = s.maintenance_target(w);
                                    let title = "启用与管理硬链接".to_string();
                                    let view = cx.new(|cx| sharing::Panel::new(target, w, cx));
                                    show(view, title, sharing::Panel::committing, w, cx);
                                })),
                        )
                    })
                    .when(local_pack, |d| {
                        d.child(
                            Button::new("open-pack-repair")
                                .outline()
                                .label("核对修复材料")
                                .tooltip("先列出缺失的文件和可用来源，确认后才会修复")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let target = s.maintenance_target(w);
                                    let title = format!("{} · 修复材料", target.instance.name);
                                    let view = cx.new(|cx| repair::Repair::new(target, cx));
                                    show(view, title, repair::Repair::committing, w, cx);
                                })),
                        )
                        .child(
                            Button::new("open-pack-update")
                                .outline()
                                .label("版本来源与更新")
                                .tooltip("比较新旧整合包，决定哪些本机变更需要带到新版")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let target = s.maintenance_target(w);
                                    let title =
                                        format!("{} · 版本来源与更新", target.instance.name);
                                    let view = cx.new(|cx| update::Update::new(target, w, cx));
                                    show(view, title, update::Update::submitting, w, cx);
                                })),
                        )
                    }),
            )
    }

    pub(super) fn dropped_addons(
        &self,
        kind: ylmcl_app::intake::Kind,
        source: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.maintenance_target(w);
        let title = match kind {
            ylmcl_app::intake::Kind::ResourcePack => "添加资源包".into(),
            ylmcl_app::intake::Kind::Shaders => "添加光影包".into(),
            _ => format!("{} · 附加内容", target.instance.name),
        };
        let view = cx.new(|cx| addons::Addons::new(target, w, cx));
        view.update(cx, |s, cx| s.receive(source, kind, w, cx));
        show(view, title, addons::Addons::committing, w, cx)
    }
    fn maintenance_target(&self, w: &Window) -> Target {
        Target {
            instance: self.row.instance.clone(),
            app: self.service.clone(),
            files: self.files.clone(),
            desktop: self.owner.clone(),
            window: w.window_handle(),
        }
    }
}

fn show<T: Render + 'static>(
    view: Entity<T>,
    title: String,
    committing: fn(&T) -> bool,
    w: &mut Window,
    cx: &mut App,
) {
    // Root already owns motion and focus restoration. In particular, do not
    // install a second delayed focus restore for the dialog that is exiting.
    w.open_dialog(cx, move |d, w, cx| {
        let close = !committing(view.read(cx));
        d.centered()
            .title(title.clone())
            .entrance(DialogEntrance::FadeSlide)
            .w((w.viewport_size().width - px(40.)).min(px(640.)))
            .keyboard(close)
            .overlay_closable(close)
            .close_button(close)
            .child(view.clone())
    });
}

fn surface(w: &Window, body: Div, actions: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .min_w_0()
        .child(
            div()
                .id("maintenance-scroll")
                .max_h((w.viewport_size().height - px(185.)).max(px(190.)))
                .overflow_y_scroll()
                .pr_2()
                .child(body),
        )
        .child(actions)
}

fn quiet(value: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(value.into())
}

fn message(
    id: &'static str,
    value: impl Into<SharedString>,
    error: bool,
    cx: &App,
) -> impl IntoElement {
    let value = value.into();
    div()
        .id(id)
        .test_support()
        .role(if error { Role::Alert } else { Role::Status })
        .aria_label(value.clone())
        .text_sm()
        .text_color(if error {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        })
        .child(value)
}

fn actions(cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .justify_end()
        .items_center()
        .gap_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_3()
}

fn archive_picker(
    label: &'static str,
    supplied: Option<PathBuf>,
    cx: &App,
) -> impl Future<Output = Result<Option<PathBuf>, String>> + use<> {
    let prompt = crate::intake::select(
        cx,
        supplied,
        PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label.into()),
        },
    );
    async move {
        prompt
            .await
            .map(|paths| paths.and_then(|v| v.into_iter().next()))
    }
}

struct Evidence {
    id: &'static str,
    title: String,
    lines: Vec<SharedString>,
    open: crate::disclosure::Disclosure,
}

fn evidence(
    id: &'static str,
    title: impl Into<String>,
    lines: impl IntoIterator<Item = String>,
    cx: &mut App,
) -> Option<Entity<Evidence>> {
    let lines: Vec<_> = lines.into_iter().map(SharedString::from).collect();
    if lines.is_empty() {
        return None;
    }
    Some(cx.new(|_| Evidence {
        id,
        title: title.into(),
        lines,
        open: Default::default(),
    }))
}

impl Render for Evidence {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.open.open();
        let count = self.lines.len();
        let border = cx.theme().border;
        div()
            .border_t_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Button::new(self.id)
                    .ghost()
                    .w_full()
                    .aria_expanded(open)
                    .accessibility_label(format!("{}，{} 项", self.title, count))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_left()
                                    .child(format!("{} · {count}", self.title)),
                            )
                            .child(self.open.arrow(w, cx)),
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.open.toggle(cx.reduce_motion());
                        cx.notify();
                    })),
            )
            .when(open, |d| {
                let list = uniform_list(
                    "lines",
                    count,
                    cx.processor(|s, range: Range<usize>, _, cx| {
                        range
                            .filter_map(|i| s.lines.get(i))
                            .map(|text| {
                                div()
                                    .h(px(28.))
                                    .px_2()
                                    .truncate()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(text.clone())
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .h(px((count as f32 * 28.).min(168.)));
                d.child(
                    div()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(border)
                        .child(list),
                )
                .child(
                    div().flex().justify_end().child(
                        Button::new("copy-evidence")
                            .ghost()
                            .label("复制全部")
                            .on_click(cx.listener(|s, _, _, cx| {
                                let data = s
                                    .lines
                                    .iter()
                                    .map(|x| x.as_ref())
                                    .collect::<Vec<&str>>()
                                    .join("\n");
                                cx.write_to_clipboard(ClipboardItem::new_string(data));
                            })),
                    ),
                )
            })
    }
}

fn reserve_label(result: Result<ylmcl_contract::PackReserveEstimate, String>) -> String {
    match result {
        Ok(size) => match size.declared_bytes {
            Some(declared) => format!(
                "预计额外占用 {}。",
                bytes(size.archive_bytes.saturating_add(declared))
            ),
            None => format!("原包 {}，外链资源大小暂未知。", bytes(size.archive_bytes)),
        },
        Err(e) => format!("暂不能估算额外空间：{e}"),
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
