mod clients;
mod library;
mod overview;
mod settings;
mod shell;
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
/// Keep the selected server and all actions together. The decorative
/// renderer is separate from the text carrying the actual service state.
pub(in crate::server) fn console_stage(
    core: &Entity<crate::command_core::Core>,
    width: f32,
    height: f32,
    content: Div,
) -> Div {
    let small = width < 1080. || height < 700.;
    // Let the core share the hero with the operating controls. Retain at
    // least 440 logical pixels for names, context and the three actions.
    let available = (width - if width >= 1150. { 156. } else { 142. }).max(640.);
    let edge = ((height - 56.) * if small { 0.39 } else { 0.435 })
        .clamp(213., (available * 0.35).clamp(224., 388.));
    let inset = (available * 0.105).min((available - edge - 440.).max(14.));
    crate::ui::row()
        .w_full()
        .relative()
        .flex_shrink_0()
        .min_h(px(edge + 10.))
        .overflow_hidden()
        .rounded(px(18.))
        .bg(linear_gradient(
            90.,
            linear_color_stop(rgb(0x152333), 0.),
            linear_color_stop(rgb(0x06080d), 0.53),
        ))
        .child(
            content
                .flex_1()
                .justify_center()
                .pl(px(if small { 24. } else { 38. }))
                .py(px(if small { 16. } else { 21. })),
        )
        .child(
            crate::ui::row()
                .mr(px(inset))
                .flex_shrink_0()
                .child(crate::command_core::Core::badge(core, edge)),
        )
}

fn nav_button(
    id: &'static str,
    label: &'static str,
    glyph: Glyph,
    selected: bool,
    cx: &App,
) -> Button {
    let t = cx.theme();
    let (word, hint) = match id {
        "operations" => ("概况", "开停服、运行情况和本机入服"),
        "terminal" => ("终端", "查看服务端输出与发送命令"),
        "players" => ("玩家", "查询在线名单和玩家权限"),
        "config-space" => ("配置", "配置文件、模组插件、待执行改动和启动参数"),
        "backup-space" => ("备份", "世界回退点、整服备份和恢复"),
        "duty" => ("交班", "维护记录、待办和运行诊断"),
        "workspace-preferences" => ("设置", "本机客户端、快捷命令和概况显示"),
        "operator-downloads-rail" => ("下载", "发现服务端资源、已下载的文件和建服任务"),
        "server-library" => ("服务器", "切换、创建和接入服务器"),
        "panel-operations" => ("概况", "远程面板返回的进程状态"),
        "panel-logs" => ("输出", "按需查看面板日志或最近运行输出"),
        "panel-recovery" => ("备份", "查看面板备份与存档归档"),
        "panel-properties" => ("配置", "查看远程服务器配置文件"),
        _ => (label, label),
    };
    Button::new(id)
        .ghost()
        .w_full()
        .h(px(54.))
        .p_0()
        .rounded(px(11.))
        .toggled(selected)
        .accessibility_label(label)
        .tooltip(hint)
        .when(selected, |d| d.bg(t.primary.opacity(0.105)))
        .child(
            crate::ui::column()
                .w_full()
                .h_full()
                .justify_center()
                .items_center()
                .gap(px(4.))
                .text_color(if selected {
                    t.primary
                } else {
                    t.muted_foreground
                })
                .child(Icon::from(glyph).size(px(19.)))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(word),
                ),
        )
}
impl Workspace {
    pub(super) fn goto(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let from_global = self.tab.is_global();
        let needs_console = tab.reads_console() && !self.tab.reads_console();
        let entering_trial = tab == Tab::Overview
            && self.tab != tab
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
                server.caption(),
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
                    .get_or_insert_with(|| super::workshop::Workshop::new(owner, w));
                work.open(tab, b, linked.as_ref(), s.service.clone(), w, cx);
                cx.notify();
            });
        }
        self.tab = tab;
        self.client_settings = false;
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
            let (id,caption)=(row.id.clone(),row.caption());
            self.with_window(cx, move |s, w, cx| {
                if s.tab == Tab::Duty && s.selected.as_ref() == Some(&id) {
                    s.duty.update(cx, |d, cx| d.open(id, caption, w, cx));
                }
            });
        }
        self.evidence = None;
        if tab == Tab::Terminal && self.follow {
            self.scroll_to_tail()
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

    fn sidebar(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let rail = if width >= 1150. { 96. } else { 82. };
        let gap = ((height - 578.) / 17.).clamp(2., 12.);
        let mut side = div()
            .w(px(rail))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(gap))
            .px(px(if rail > 90. { 12. } else { 8. }))
            .py(px(if height <= 690. { 8. } else { 15. }))
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.border.opacity(0.63));
        if self.selected_row().is_some_and(|r| r.provider.is_some()) {
            use super::remote::Page as RemotePage;
            let page = self.remote.as_ref().map(|s| s.read(cx).page());
            let pterodactyl =
                self.selected_row().and_then(|r| r.provider.as_deref()) == Some("pterodactyl");
            for (key, label, icon, dest) in [
                (
                    "panel-operations",
                    "运行概况",
                    Glyph::Activity,
                    RemotePage::Overview,
                ),
                (
                    "panel-logs",
                    if pterodactyl {
                        "日志文件"
                    } else {
                        "运行输出"
                    },
                    Glyph::Terminal,
                    RemotePage::Logs,
                ),
                (
                    "panel-properties",
                    "配置文件",
                    Glyph::Settings2,
                    RemotePage::Config,
                ),
                (
                    "panel-recovery",
                    "面板备份",
                    Glyph::Archive,
                    RemotePage::Backups,
                ),
            ] {
                let current = page == Some(dest);
                side = side.child(
                    nav_button(key, label, icon, !self.tab.is_global() && current, cx).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.goto(Tab::Overview, cx);
                            if let Some(view) = &s.remote {
                                view.update(cx, |v, cx| v.go(dest, cx));
                            }
                        }),
                    ),
                );
            }
        } else if self.selected.is_some() {
            for (id, label, glyph, tab, active, blocked) in [
                (
                    "operations",
                    "运行概况",
                    Glyph::Activity,
                    Tab::Overview,
                    self.tab == Tab::Overview,
                    false,
                ),
                (
                    "terminal",
                    "终端",
                    Glyph::Terminal,
                    Tab::Terminal,
                    self.tab == Tab::Terminal,
                    false,
                ),
                (
                    "players",
                    "玩家",
                    Glyph::Users,
                    Tab::Players,
                    self.tab == Tab::Players,
                    self.selected_row().is_none_or(|s| s.provider.is_some()),
                ),
                (
                    "config-space",
                    "配置与扩展",
                    Glyph::Settings2,
                    Tab::Config,
                    matches!(
                        self.tab,
                        Tab::Setup | Tab::Config | Tab::Changes | Tab::Extensions
                    ),
                    self.details.is_none(),
                ),
                (
                    "backup-space",
                    "备份与恢复",
                    Glyph::Archive,
                    Tab::Points,
                    matches!(self.tab, Tab::Backups | Tab::Points),
                    self.selected_row().is_none_or(|s| s.provider.is_some()),
                ),
                (
                    "duty",
                    "维护与交班",
                    Glyph::NotebookPen,
                    Tab::Duty,
                    self.tab == Tab::Duty,
                    false,
                ),
            ] {
                side = side.child(
                    nav_button(id, label, glyph, active, cx)
                        .disabled(blocked)
                        .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
                );
            }
        }
        side = side
            .child(div().flex_1())
            .child(div().h(px(1.)).mx_1().my_1().bg(t.border.opacity(0.68)));
        if self.selected_row().is_some_and(|r| r.provider.is_none()) {
            side = side.child(
                nav_button(
                    "workspace-preferences",
                    "工作台设置",
                    Glyph::SlidersHorizontal,
                    self.tab == Tab::Preferences,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Preferences, cx))),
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
    fn tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = crate::ui::row().flex_shrink_0().flex_wrap().gap_1();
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
            _ => &[],
        };
        for &(tab, id, label) in order {
            let icon = match tab {
                Tab::Config => Glyph::FileText,
                Tab::Extensions => Glyph::Puzzle,
                Tab::Changes => Glyph::NotebookPen,
                Tab::Setup => Glyph::SlidersHorizontal,
                Tab::Backups => Glyph::Archive,
                Tab::Points => Glyph::ArchiveRestore,
                Tab::Tasks => Glyph::Clock,
                _ => Glyph::Download,
            };
            tabs = tabs.child(
                crate::ui::tab(id, label, icon, self.tab == tab, cx)
                    .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
            );
        }
        tabs
    }
}
impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(w.viewport_size().width);
        let rail = self.installed && !self.rows.is_empty();
        let compact = width < 1080.;
        let deck = self.command_deck(cx);
        let running = self.is_open()
            && !self.tab.is_global()
            && self.selected_row().is_some_and(|row| {
                if row.provider.is_some() {
                    self.remote
                        .as_ref()
                        .is_some_and(|v| v.read(cx).confirmed_running())
                } else {
                    self.status.as_ref().is_some_and(|s| s.state == "running")
                }
            });
        let height = f32::from(w.viewport_size().height);
        let welcome = self.tab == Tab::Library
            && self.rows.is_empty()
            && self.detached.is_none()
            && !self.import.open;
        let hero = deck || welcome || !self.installed;
        self.core
            .update(cx, |core, cx| core.update_scene(!hero, running, cx));
        if self.installed && !welcome {
            self.release_intro(cx);
        }
        let mut content = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(if compact { 11. } else { 15. }))
            .px(px(if compact { 20. } else { 30. }))
            .py(px(if compact { 15. } else { 20. }))
            .when(!hero, |d| {
                // Share the existing vertical padding with the compact core.
                // Keep all command fields and scroll viewports at their old height.
                let edge = if compact || height < 710. { 60. } else { 76. };
                d.child(
                    crate::ui::row()
                        .relative()
                        .w_full()
                        .flex_shrink_0()
                        .min_h(px(44.))
                        .child(
                            div()
                                .w(px(edge))
                                .flex_shrink_0()
                                .h(px(44.))
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top(px((44. - edge) * 0.5))
                                        .child(crate::command_core::Core::badge(&self.core, edge)),
                                ),
                        )
                        .child(div().min_w_0().flex_1().child(self.header(cx))),
                )
            });
        if let Some(error) = self.read_error.as_ref().filter(|e| e.as_str() != NO_SUITE) {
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
            let owns_scroll = matches!(self.tab, Tab::Downloads | Tab::Create);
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
                    .when(owns_scroll, |d| d.flex().flex_col())
                    .when(!owns_scroll, |d| d.overflow_y_scroll())
                    .child(if self.tab == Tab::Library {
                        self.library(width, height, cx)
                    } else if self.tab == Tab::Connect {
                        div().children(self.connection.clone())
                    } else {
                        div()
                            .when(owns_scroll, |d| d.flex_1().min_h_0().flex().flex_col())
                            .children(self.intake.clone())
                    }),
            );
        } else if self.selected_row().is_some_and(|r| r.provider.is_some()) {
            content = content.children(self.remote.clone());
        } else if self.selected.is_some() {
            if matches!(
                self.tab,
                Tab::Config
                    | Tab::Extensions
                    | Tab::Changes
                    | Tab::Setup
                    | Tab::Points
                    | Tab::Backups
            ) {
                content = content.child(self.tabs(cx));
            }
            if self.tab == Tab::Preferences {
                content = content.child(self.settings_tabs(cx));
            }
            content = match self.tab {
                Tab::Terminal => content.child(self.terminal(cx)),
                tab => content.child(
                    div()
                        .id(SharedString::from(format!(
                            "operator-content-{:?}-{}",
                            self.tab,
                            self.tab == Tab::Preferences && self.client_settings
                        )))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            if matches!(
                                tab,
                                Tab::Points
                                    | Tab::Extensions
                                    | Tab::Config
                                    | Tab::Changes
                                    | Tab::Backups
                            ) {
                                div().children(self.workshop.as_ref().and_then(|a| a.view(tab)))
                            } else if tab == Tab::Players {
                                div().children(self.players.clone())
                            } else if tab == Tab::Setup {
                                self.setup(cx)
                            } else if tab == Tab::Duty {
                                div().child(self.duty.clone())
                            } else if tab == Tab::Preferences {
                                self.preferences(cx)
                            } else {
                                self.overview(width, height, cx)
                            },
                        ),
                ),
            };
        } else {
            content = content.child(
                div()
                    .id("no-fleet")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(if !self.installed {
                        self.entry_guide(width, cx)
                    } else {
                        crate::ui::column()
                            .child(section("选择要管理的服务器", cx))
                            .child(small(
                                "从顶部切换服务器，或打开「管理服务器」查看所有接入位置。",
                                cx,
                            ))
                    }),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(cx.theme().foreground)
            .bg(cx.theme().background)
            .font(crate::view::product_font())
            .text_size(px(15.))
            .capture_key_down(
                cx.listener(|s, e: &KeyDownEvent, _, cx| s.core.update(cx, |v, cx| v.key(e, cx))),
            )
            .child(self.operator_bar(rail, width, cx))
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(rail, |d| {
                        d.child(self.sidebar(width, f32::from(w.viewport_size().height), cx))
                    })
                    .child(content),
            )
    }
}
