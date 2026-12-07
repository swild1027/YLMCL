mod library;
mod clients;
mod overview;
mod settings;
mod terminal;
use super::{
    workspace::{Pick, Tab, ToPlayer, Workspace},
    *,
};
use crate::picker::Field as Select;
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, TitleBar,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
    },
    prelude::FluentBuilder as _,
    *,
};
fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.5))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(30.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
fn section(text: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .pt_4()
        .border_t_1()
        .border_color(cx.theme().border)
        .text_size(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
fn pair(label: &'static str, value: String, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .gap_3()
        .items_start()
        .py_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(small(label, cx).w(px(92.)).flex_shrink_0())
        .child(div().flex_1().min_w_0().child(value))
}
fn nav_button(
    id: &'static str,
    label: &'static str,
    icon: Glyph,
    selected: bool,
    cx: &App,
) -> Button {
    crate::art::rail_item(id, label, icon, selected, true, None, cx)
}
impl Workspace {
    pub(super) fn goto(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let from_global = self.tab.is_global();
        let needs_console = tab.reads_console() && !self.tab.reads_console();
        let entering_trial = tab == Tab::Overview && self.tab != tab
            && self.details.as_ref().is_some_and(|i| i.lineage.is_some());
        let linked = self.linked.take();
        if tab != self.tab
            && let Some(work) = &self.workshop
        {
            work.suspend(cx)
        }
        if tab == Tab::Players
            && self.players.is_none()
            && let Some(id) = self.selected.clone()
        {
            let owner = cx.weak_entity();
            let data = self.data.clone();
            let rt = self.runtime.clone();
            self.with_window(cx, move |s, w, cx| {
                if s.tab == Tab::Players && s.selected.as_ref() == Some(&id) {
                    s.players =
                        Some(cx.new(|cx| super::players::Players::new(data, id, rt, owner, w, cx)));
                    cx.notify()
                }
            });
        }
        if matches!(
            tab,
            Tab::Config | Tab::Changes | Tab::Backups | Tab::Points | Tab::Extensions | Tab::Setup
        ) && let Some(server) = self.selected_row().filter(|r| r.provider.is_none())
        {
            let b = super::workshop::Binding::new(
                self.data.clone(),
                server.id.clone(),
                server.name.clone(),
                self.runtime.clone(),
            );
            let id = server.id.clone();
            let owner = cx.weak_entity();
            self.with_window(cx, move |s, w, cx| {
                if s.tab != tab || s.selected.as_ref() != Some(&id) {
                    return;
                }
                let work = s
                    .workshop
                    .get_or_insert_with(|| super::workshop::Workshop::new(b.clone(), owner, w, cx));
                work.attach(w, cx);
                match tab {
                    Tab::Setup => work.open_startup(b, s.service.clone(), w, cx),
                    Tab::Points => work.points.update(cx, |e, cx| e.load(w, cx)),
                    Tab::Extensions => work.extensions.update(cx, |e, cx| {
                        if let Some(id) = linked.as_ref().and_then(|v| v["id"].as_str()) {
                            e.target(id, w, cx)
                        }
                        e.load(cx)
                    }),
                    Tab::Config => work.config.update(cx, |e, cx| e.enter(w, cx)),
                    Tab::Changes => work.maintenance.update(cx, |e, cx| {
                        e.expect_draft(
                            linked
                                .as_ref()
                                .filter(|v| v["kind"] == "draft")
                                .and_then(|v| v["id"].as_str())
                                .map(str::to_owned),
                        );
                        let record = linked
                            .as_ref()
                            .filter(|v| v["kind"] == "maintenance")
                            .and_then(|v| v["id"].as_str())
                            .map(str::to_owned);
                        e.load_record(record, w, cx)
                    }),
                    Tab::Backups => work.backups.update(cx, |e, cx| {
                        if let Some(id) = linked.as_ref().and_then(|v| v["id"].as_str()) {
                            e.target(id.into())
                        }
                        e.load(w, cx)
                    }),
                    _ => {}
                }
                cx.notify();
            });
        }
        self.tab = tab;
        self.load_shortcut_editor(cx);
        self.maybe_load_clients(cx);
        if tab != Tab::Connect {
            self.connection = None;
        }
        self.sync_remote(cx);
        if tab.is_global() && !from_global && self.selected.is_some() && !self.loading {
            // Let a fleet reload finish; stop only the periodic dashboard read.
            self.cancel_observation();
        }
        self.show_intake(tab, cx);
        if from_global && !tab.is_global() {
            self.read(self.details.is_none(), cx);
        } else if needs_console || entering_trial {
            self.read(false, cx);
        }
        if tab == Tab::Duty
            && let Some(row) = self.selected_row().filter(|r| r.provider.is_none())
        {
            let (id, caption) = (row.id.clone(), row.name.clone());
            self.with_window(cx, move |s, w, cx| {
                if s.tab == Tab::Duty && s.selected.as_ref() == Some(&id) {
                    s.duty.update(cx, |d, cx| d.open(id, caption, w, cx));
                }
            });
        }
        self.evidence = None;
        if tab == Tab::Terminal && self.follow {
            self.scroll_to_tail(cx)
        }
        cx.notify()
    }
    pub(super) fn show_intake(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let page = match tab {
            Tab::Create => Some(super::intake::Page::Create),
            Tab::Tasks => Some(super::intake::Page::Tasks),
            Tab::Downloads => Some(super::intake::Page::Resources),
            _ => None,
        };
        if self.installed && (tab == Tab::Downloads || self.intake.is_none() && page.is_some()) {
            let data = self.data.clone();
            let service = self.service.clone();
            let runtime = self.runtime.clone();
            let owner = cx.weak_entity();
            self.with_window(cx, move |s, w, cx| {
                if s.tab != tab || !s.is_open() || !s.installed {
                    return;
                }
                let target = (tab == Tab::Downloads)
                    .then(|| super::intake::ExtensionTarget::from_workspace(s));
                let intake = s.intake.get_or_insert_with(|| {
                    cx.new(|cx| super::intake::Intake::new(data, service, runtime, owner, w, cx))
                });
                intake.update(cx, |i, cx| {
                    if let Some(target) = target {
                        i.set_extension_target(target, w, cx);
                    }
                    i.show(page, cx);
                });
                cx.notify();
            });
        } else if let Some(intake) = &self.intake {
            intake.update(cx, |i, cx| i.show(page, cx));
        }
    }

    pub(super) fn open_server(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.is_open() || self.writing {
            return;
        }
        self.tab = Tab::Overview;
        self.show_intake(Tab::Overview, cx);
        self.reload_fleet(Some(id), cx);
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let mut side = div()
            .w(px(216.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(13.))
            .py(px(19.))
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .pb_5()
                    .border_b_1()
                    .border_color(t.border)
                    .child(img(self.emblem.clone()).size(px(36.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("YLMCL"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(t.primary)
                                    .child("服主控制台"),
                            ),
                    ),
            )
            .child(small("当前服务器", cx).pt_2().pl_2())
            .child(
                div().w_full().h(px(38.)).flex_shrink_0().child(
                    Select::new(&self.selector)
                        .accessibility_label("当前服务器")
                        .placeholder(if self.rows.is_empty() {
                            "尚未接入"
                        } else {
                            "选择服务器"
                        })
                        .search_placeholder("查找服务器")
                        .menu_width(px(320.))
                        .disabled(self.writing || self.rows.is_empty()),
                ),
            );
        if self.selected_row().is_some_and(|r| r.provider.is_some()) {
            use super::remote::Page as RemotePage;
            let page = self.remote.as_ref().map(|s| s.read(cx).page());
            let can_read = self
                .remote
                .as_ref()
                .is_some_and(|s| s.read(cx).can_read_file());
            for (key, label, icon, dest, shown) in [
                (
                    "panel-operations",
                    "运行",
                    Glyph::LayoutDashboard,
                    RemotePage::Overview,
                    true,
                ),
                (
                    "panel-properties",
                    "配置文件",
                    Glyph::Settings2,
                    RemotePage::Config,
                    can_read,
                ),
                (
                    "panel-recovery",
                    "备份",
                    Glyph::Archive,
                    RemotePage::Backups,
                    true,
                ),
            ] {
                if shown {
                    let current = page == Some(dest)
                        || dest == RemotePage::Overview && page == Some(RemotePage::Logs);
                    side = side.child(
                        nav_button(key, label, icon, !self.tab.is_global() && current, cx)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.goto(Tab::Overview, cx);
                                if let Some(view) = &s.remote {
                                    view.update(cx, |v, cx| v.go(dest, cx));
                                }
                            })),
                    );
                }
            }
        } else if self.selected.is_some() {
            side = side
                .child(
                    nav_button(
                        "operations",
                        "运行",
                        Glyph::LayoutDashboard,
                        matches!(
                            self.tab,
                            Tab::Overview | Tab::Terminal | Tab::Duty | Tab::Preferences
                        ),
                        cx,
                    )
                    .disabled(self.selected.is_none())
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Overview, cx))),
                )
                .child(
                    nav_button(
                        "players",
                        "玩家",
                        Glyph::Users,
                        self.tab == Tab::Players,
                        cx,
                    )
                    .disabled(self.selected_row().is_none_or(|s| s.provider.is_some()))
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Players, cx))),
                )
                .child(
                    nav_button(
                        "config-space",
                        "配置与扩展",
                        Glyph::Settings2,
                        matches!(
                            self.tab,
                            Tab::Setup | Tab::Config | Tab::Changes | Tab::Extensions
                        ),
                        cx,
                    )
                    .disabled(self.selected_row().is_none() || self.details.is_none())
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Config, cx))),
                )
                .child(
                    nav_button(
                        "backup-space",
                        "备份",
                        Glyph::Archive,
                        matches!(self.tab, Tab::Backups | Tab::Points),
                        cx,
                    )
                    .disabled(self.selected_row().is_none_or(|r| r.provider.is_some()))
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Points, cx))),
                );
        }
        side = side
            .child(
                nav_button(
                    "operator-downloads-rail",
                    "下载中心",
                    Glyph::Download,
                    matches!(self.tab, Tab::Downloads | Tab::Tasks),
                    cx,
                )
                .disabled(!self.installed)
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Downloads, cx))),
            )
            .child(div().flex_1())
            .child(
                nav_button(
                    "server-library",
                    "管理服务器",
                    Glyph::Server,
                    matches!(self.tab, Tab::Library | Tab::Create | Tab::Connect),
                    cx,
                )
                .disabled(self.writing || !self.installed)
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Library, cx))),
            );
        side
    }
    fn header(&self, cx: &Context<Self>) -> Div {
        let row = self.selected_row();
        let info = self.details.as_ref();
        let name = row.map_or_else(
            || "我的服务器".to_owned(),
            |r| {
                format!(
                    "{}{}",
                    r.name,
                    if info.is_some_and(|i| i.lineage.is_some()) {
                        "（测试副本）"
                    } else {
                        ""
                    }
                )
            },
        );
        div()
            .flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap_3()
            .pb_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(small(
                        match self.tab {
                            Tab::Players => "玩家",
                            Tab::Setup | Tab::Config | Tab::Changes | Tab::Extensions => {
                                "配置与扩展"
                            }
                            Tab::Backups | Tab::Points => "备份",
                            Tab::Library | Tab::Create | Tab::Connect => "服务器管理",
                            Tab::Downloads | Tab::Tasks => "下载中心",
                            _ => "运行",
                        },
                        cx,
                    ))
                    .child(title(match self.tab {
                        Tab::Overview => name,
                        Tab::Players => "玩家管理".into(),
                        Tab::Terminal => "终端".into(),
                        Tab::Duty => "维护与交班".into(),
                        Tab::Setup => "启动参数".into(),
                        Tab::Config => "配置文件".into(),
                        Tab::Changes => "待执行改动".into(),
                        Tab::Backups => "整服备份".into(),
                        Tab::Points => "世界回退点".into(),
                        Tab::Extensions => "模组插件".into(),
                        Tab::Preferences => "工作台设置".into(),
                        Tab::Library => "我的服务器".into(),
                        Tab::Create => "新建服务端".into(),
                        Tab::Tasks => "建服任务".into(),
                        Tab::Downloads => "资源下载".into(),
                        Tab::Connect => "连接远程面板".into(),
                    })),
            )
            .children(info.filter(|_| !self.tab.is_global()).map(|i| {
                small(
                    format!(
                        "{} · {} {} · 端口 {}　● {}",
                        self.selected_row().map_or("本机", |r| r.name.as_str()),
                        if i.details.kind == "Unknown" {
                            "核心待确认"
                        } else {
                            &i.details.kind
                        },
                        i.details.version.as_deref().unwrap_or(""),
                        self.status.as_ref().and_then(|s| s.local_port).unwrap_or(i.details.port),
                        self.status.as_ref().map_or("读取中", Status::label)
                    ),
                    cx,
                )
            }))
    }
    fn tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = div()
            .flex()
            .items_center()
            .gap_2()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().border);
        let order: &[(_, _, _)] = match self.tab {
            Tab::Tasks | Tab::Downloads => &[
                (Tab::Downloads, "operator-resource-downloads", "资源下载"),
                (Tab::Tasks, "operator-creation-tasks", "建服任务"),
            ],
            Tab::Setup | Tab::Config | Tab::Changes | Tab::Extensions => &[
                (Tab::Config, "config-doc", "配置文件"),
                (Tab::Extensions, "installed-extensions", "模组插件"),
                (Tab::Changes, "maintenance-plan", "待执行改动"),
                (Tab::Setup, "startup", "启动参数"),
            ],
            Tab::Points | Tab::Backups => &[
                (Tab::Points, "world-points", "世界回退点"),
                (Tab::Backups, "full-backups", "整服备份"),
            ],
            _ => &[
                (Tab::Overview, "overview", "运行概况"),
                (Tab::Terminal, "terminal", "终端"),
                (Tab::Duty, "duty", "维护与交班"),
                (Tab::Preferences, "workspace-preferences", "工作台设置"),
            ],
        };
        for &(tab, id, label) in order {
            let selected = self.tab == tab;
            tabs = tabs.child(
                div()
                    .when(selected, |d| {
                        d.border_b_2().border_color(cx.theme().primary)
                    })
                    .child(
                        Button::new(id)
                            .ghost()
                            .label(label)
                            .h(px(38.))
                            .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
                    ),
            )
        }
        tabs
    }
}
impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .px(px(32.))
            .py(px(24.))
            .child(self.header(cx));
        if let Some(error) = &self.read_error {
            content = content.child(
                div()
                    .id("read-error")
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            )
        }
        if let Some(note) = &self.notice {
            let (text, color) = match note {
                Ok(msg) => (msg, cx.theme().muted_foreground),
                Err(msg) => (msg, cx.theme().danger),
            };
            content = content.child(
                div()
                    .id("action-feedback")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .text_sm()
                    .text_color(color)
                    .child(text.clone()),
            )
        }
        if self.installed && self.tab.is_global() {
            if matches!(self.tab, Tab::Downloads | Tab::Tasks) {
                content = content.child(self.tabs(cx));
            }
            content = content.child(
                div()
                    .id(SharedString::from(if self.tab == Tab::Library {
                        "operator-library"
                    } else {
                        "operator-intake"
                    }))
                    .flex_1()
                    .min_h_0()
                    .when(self.tab == Tab::Downloads, |d| d.flex().flex_col())
                    .when(self.tab != Tab::Downloads, |d| d.overflow_y_scroll())
                    .child(if self.tab == Tab::Library {
                        self.library(cx)
                    } else if self.tab == Tab::Connect {
                        div().children(self.connection.clone())
                    } else {
                        div()
                            .when(self.tab == Tab::Downloads, |d| {
                                d.flex_1().min_h_0().flex().flex_col()
                            })
                            .children(self.intake.clone())
                    }),
            );
        } else if self.selected_row().is_some_and(|r| r.provider.is_some()) {
            content = content.children(self.remote.clone());
        } else if self.selected.is_some() {
            if self.tab != Tab::Players {
                content = content.child(self.tabs(cx));
            }
            content = match self.tab {
                Tab::Terminal => content.child(self.terminal(cx)),
                tab => content.child(
                    div()
                        .id("operator-content")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(if tab == Tab::Points {
                            div().children(self.workshop.as_ref().map(|a| a.points.clone()))
                        } else if tab == Tab::Extensions {
                            div().children(self.workshop.as_ref().map(|a| a.extensions.clone()))
                        } else if tab == Tab::Config {
                            div().children(self.workshop.as_ref().map(|a| a.config.clone()))
                        } else if tab == Tab::Changes {
                            div().children(self.workshop.as_ref().map(|a| a.maintenance.clone()))
                        } else if tab == Tab::Backups {
                            div().children(self.workshop.as_ref().map(|a| a.backups.clone()))
                        } else if tab == Tab::Players {
                            div().children(self.players.clone())
                        } else if tab == Tab::Setup {
                            self.setup(cx)
                        } else if tab == Tab::Duty {
                            div().child(self.duty.clone())
                        } else if tab == Tab::Preferences {
                            self.preferences(cx)
                        } else {
                            self.overview(cx)
                        }),
                ),
            };
        } else {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section(
                        if self.loading {
                            "正在读取服务器"
                        } else if self.rows.is_empty() {
                            "尚未接入服务器"
                        } else {
                            "选择要管理的服务器"
                        },
                        cx,
                    ))
                    .child(small(
                        if !self.installed {
                            "载入已签名的套件后，可接入现有服务器。"
                        } else {
                            "从左侧选择服务器，或打开「管理服务器」。"
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("install-suite")
                                    .outline()
                                    .label("载入服主套件")
                                    .disabled(self.writing)
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.choose(Pick::Package, cx)),
                                    ),
                            )
                            .child(
                                Button::new("fleet-refresh")
                                    .outline()
                                    .label("刷新清单")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.reload_fleet(s.selected.clone(), cx)
                                    })),
                            ),
                    ),
            );
        }
        div()
            .size_full()
            .flex()
            .text_color(cx.theme().foreground)
            .bg(cx.theme().background)
            .font(crate::view::product_font())
            .text_size(px(15.))
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        TitleBar::new().h(px(50.)).child(
                            div()
                                .w_full()
                                .flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    crate::view::caption_commands()
                                        .id("workspace-modes")
                                        .role(Role::Navigation)
                                        .aria_label("工作区模式")
                                        .gap(px(2.))
                                        .child(
                                            crate::modules::mode("switch-player", false, false, cx)
                                                .on_click(
                                                    cx.listener(|_, _, _, cx| cx.emit(ToPlayer)),
                                                ),
                                        )
                                        .child(crate::modules::mode(
                                            "operator-mode",
                                            true,
                                            true,
                                            cx,
                                        )),
                                )
                                .child(div().flex_1())
                                .child(
                                    crate::view::caption_commands().child(
                                        Button::new("suite-package")
                                            .ghost()
                                            .icon(Icon::from(Glyph::Puzzle))
                                            .label("扩展与模块")
                                            .disabled(self.writing)
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                crate::modules::Modules::show(&s.modules, w, cx)
                                            })),
                                    ),
                                ),
                        ),
                    )
                    .child(content),
            )
    }
}
