//! Identity stays visible while switching between the dashboard, live
//! console, staging and recovery. The side rail never performs an operation.
use super::*;
use crate::ui;
use ylmcl_desktop_host::{distribution, suite_install};

pub(super) fn scene() -> Arc<Image> {
    use std::sync::OnceLock;
    static NIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    NIGHT
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../../assets/observatory.webp").to_vec(),
            ))
        })
        .clone()
}

impl Workspace {
    pub(in crate::server) fn release_intro(&mut self, cx: &mut Context<Self>) {
        if let Some(preview) = self.intro.take() {
            cx.defer(move |cx| {
                scene().evict_decoded(cx);
                if let Some(p) = preview.get() {
                    cx.drop_image(p.clone(), None);
                }
            });
        }
    }
}
pub(super) fn panorama(
    workspace: &Workspace,
    height: f32,
    top: &'static str,
    heading: &'static str,
    detail: &'static str,
) -> Div {
    let preview = workspace.intro.get_or_init(Default::default).clone();
    let pixels = include_bytes!(concat!(env!("OUT_DIR"), "/night.bgra"));
    // Usually the first read resolves into a real dashboard. Avoid decoding
    // the full panorama for an introduction that only lives for one frame.
    let art = if workspace.loading && !workspace.installed {
        img(crate::art::first_sky(&preview, pixels))
    } else {
        img(scene().with_preview(move || crate::art::first_sky(&preview, pixels)))
    };
    let edge = height - 8.;
    ui::row()
        .w_full()
        .gap_0()
        .h(px(height))
        .flex_shrink_0()
        .overflow_hidden()
        .relative()
        .rounded(px(17.))
        .bg(rgb(0x06080d))
        .child(
            art.size_full()
                .absolute()
                .inset_0()
                .rounded(px(17.))
                .object_fit(ObjectFit::Cover),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(17.))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(rgb(0x06080d), 0.43),
                    linear_color_stop(rgb(0x06080d).opacity(0.10), 0.97),
                )),
        )
        .child(
            div()
                .relative()
                .flex_shrink_0()
                .ml(px(7.))
                .child(crate::command_core::Core::badge(&workspace.core, edge)),
        )
        .child(
            ui::column()
                .flex_1()
                .relative()
                .justify_center()
                .h_full()
                .pl(px(12.))
                .pr(px(20.))
                .gap_2()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(0xffc784))
                        .font_weight(FontWeight::BOLD)
                        .child(top),
                )
                .child(
                    div()
                        .text_size(px(if height > 190. { 34. } else { 28. }))
                        .line_height(px(44.))
                        .text_color(white())
                        .font_weight(FontWeight::BOLD)
                        .child(heading),
                )
                .child(
                    div()
                        .max_w(relative(0.66))
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .text_color(rgb(0xd6dfed))
                        .child(detail),
                ),
        )
}

pub(super) fn state_ink(status: &Status, cx: &App) -> Hsla {
    let t = cx.theme();
    match status.state.as_str() {
        "failed" => t.danger,
        "running" => {
            if t.background.l < 0.5 {
                rgb(0x81e4be).into()
            } else {
                rgb(0x166b53).into()
            }
        }
        "stopped" => t.muted_foreground,
        _ => t.primary,
    }
}

impl Workspace {
    pub(super) fn command_deck(&self, cx: &App) -> bool {
        if !self.installed || self.tab != Tab::Overview {
            return false;
        }
        let Some(row) = self.selected_row() else {
            return false;
        };
        if row.provider.is_some() {
            return self
                .remote
                .as_ref()
                .is_some_and(|view| view.read(cx).page() == crate::server::remote::Page::Overview);
        }
        self.details.is_some() && self.status.is_some()
    }

    pub(super) fn run_label(&self, i: &ContextInfo) -> String {
        let current = self.status.as_ref();
        if let Some(m)=current.and_then(|s|s.mcdr.as_ref()) {
            return if !m.connected {
                "游戏运行状态未知".into()
            } else if m.owned {
                "本机连接    ·    由 YLMCL 打开 MCDR".into()
            } else {
                "本机连接    ·    MCDR 由外部启动".into()
            };
        }
        let live = current.is_some_and(|s| !s.stopped());
        let run = current
            .filter(|_| live)
            .and_then(|s| s.run_identity.as_ref());
        let kind = run.map_or(&i.details.kind, |r| &r.kind);
        let version = run.map_or(i.details.version.as_deref(), |r| r.version.as_deref());
        let port = if live {
            current.and_then(|s| s.join_port(&i.details))
        } else {
            Some(i.details.port).filter(|p| *p > 0)
        };
        let origin = if !live {
            "下次启动"
        } else if run.is_some() {
            "本次运行"
        } else {
            "已保存配置"
        };
        let kind = if kind == "Unknown" {
            "核心待确认"
        } else if kind.eq_ignore_ascii_case("vanilla") {
            "原版"
        } else {
            kind.as_str()
        };
        format!(
            "{origin}    ·    {kind} {}    ·    端口 {}",
            version.unwrap_or(""),
            port.map_or_else(|| "待确认".into(), |p| p.to_string())
        )
    }

    pub(super) fn header(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let global = self.tab.is_global();
        let heading = match self.tab {
            Tab::Overview => match self.remote.as_ref().map(|v| v.read(cx).page()) {
                Some(crate::server::remote::Page::Config) => "配置文件",
                Some(crate::server::remote::Page::Backups) => "面板备份",
                Some(crate::server::remote::Page::Logs) => "运行输出",
                _ => "运行概况",
            },
            Tab::Terminal => "终端",
            Tab::Players => "玩家",
            Tab::Duty => "维护与交班",
            Tab::Setup | Tab::Config | Tab::Changes | Tab::Extensions => "配置与扩展",
            Tab::Points | Tab::Backups => "备份与恢复",
            Tab::Preferences => "工作台设置",
            Tab::Library => "我的服务器",
            Tab::Create => "新建服务端",
            Tab::Downloads | Tab::Tasks => "下载中心",
            Tab::Connect => "连接远程面板",
        };
        if global {
            return ui::heading(heading).flex_shrink_0();
        }
        let Some(row) = self.selected_row() else {
            return ui::heading(heading);
        };
        let remote = row.provider.is_some();
        let info = self.details.as_ref();
        let trial = info.is_some_and(|i| i.lineage.is_some());
        let purpose = if remote {
            "远程面板"
        } else if trial {
            "测试副本"
        } else if info.is_none() {
            "本机服务器"
        } else {
            "正式服"
        };
        let location = row.root.trim_start_matches(r"\\?\");
        let caption = if remote {
            row.name.clone()
        } else {
            format!("{}\n{}", row.name, location)
        };
        let current = self.status.as_ref();
        ui::row()
            .w_full()
            .flex_shrink_0()
            .gap_3()
            .child(ui::heading(heading).text_size(px(26.)).line_height(px(38.)))
            .child(div().flex_1())
            .child(
                ui::column()
                    .items_end()
                    .max_w(relative(0.66))
                    .gap_0()
                    .child(
                        ui::row()
                            .child(ui::tag(
                                purpose,
                                if trial { t.primary } else { t.muted_foreground },
                            ))
                            .child(
                                Button::new("overview")
                                    .ghost()
                                    .h(px(26.))
                                    .px_1()
                                    .min_w_0()
                                    .accessibility_label(format!("{} · 运行概况", row.caption()))
                                    .tooltip(caption)
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(row.caption()),
                                    )
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.goto(Tab::Overview, cx);
                                        if let Some(panel) = &s.remote {
                                            panel.update(cx, |v, cx| {
                                                v.go(crate::server::remote::Page::Overview, cx)
                                            });
                                        }
                                    })),
                            ),
                    )
                    .children(
                        info.filter(|_| !remote)
                            .map(|i| ui::note(self.run_label(i), cx).truncate()),
                    ),
            )
            .children(current.filter(|_| !remote).map(|st| {
                let ink = state_ink(st, cx);
                ui::row()
                    .flex_shrink_0()
                    .rounded(px(9.))
                    .px_3()
                    .py_2()
                    .bg(ink.opacity(0.09))
                    .child(div().size(px(7.)).bg(ink).rounded_full())
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .child(st.label().to_owned()),
                    )
            }))
    }

    pub(super) fn operator_bar(
        &self,
        rail: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        use crate::view::{brand, caption_commands};
        let t = cx.theme();
        let global = !rail && self.installed;
        TitleBar::new().h(px(56.)).child(
            ui::row()
                .w_full()
                .h_full()
                .gap_3()
                .pl_2()
                .pr_2()
                .child(brand(cx))
                .child(div().w(px(1.)).h(px(20.)).bg(t.border))
                .child(
                    div()
                        .id("operator-mode")
                        .role(Role::Label)
                        .aria_label("服主端模式")
                        .text_color(t.primary)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if width < 1020. {
                            "服主"
                        } else {
                            "服主控制台"
                        }),
                )
                .when(rail, |row| {
                    row.child(
                        caption_commands().child(
                            div()
                                .w(px((width * 0.21).clamp(174., 288.)))
                                .h(px(36.))
                                .child(
                                    Select::new(&self.selector)
                                        .accessibility_label("当前服务器")
                                        .placeholder("选择服务器")
                                        .search_placeholder("查找服务器")
                                        .menu_width(px(335.))
                                        .disabled(self.writing || self.rows.is_empty()),
                                ),
                        ),
                    )
                })
                .child(div().flex_1().min_w(px(10.)))
                .child(
                    caption_commands()
                        .id("workspace-modes")
                        .role(Role::Navigation)
                        .aria_label("工作区模式")
                        .gap_2()
                        .when(global, |b| {
                            b.child(
                                Button::new("server-library")
                                    .ghost()
                                    .icon(ui::icon(Glyph::Server))
                                    .label("管理服务器")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Library, cx))),
                            )
                            .child(
                                Button::new("operator-downloads-rail")
                                    .ghost()
                                    .icon(ui::icon(Glyph::Download))
                                    .label("下载中心")
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.goto(Tab::Downloads, cx)),
                                    ),
                            )
                        })
                        .child(
                            Button::new("switch-player")
                                .ghost()
                                .icon(ui::icon(Glyph::Gamepad2))
                                .label("回到游玩")
                                .accessibility_label("客户端模式")
                                .tooltip("返回上次的玩家页面。本机服务端会继续运行。")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(ToPlayer))),
                        )
                        .child(
                            Button::new("suite-package")
                                .ghost()
                                .icon(ui::icon(Glyph::Puzzle))
                                .when(width >= 1030., |b| b.label("服主套件"))
                                .accessibility_label("服主套件")
                                .tooltip("查看套件状态与安装方式")
                                .disabled(self.writing)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    crate::modules::Modules::show(&s.modules, w, cx)
                                })),
                        ),
                ),
        )
    }

    pub(super) fn entry_guide(&self, width: f32, cx: &Context<Self>) -> Div {
        let local = suite_install::verification_configured();
        let online = local && distribution::configured();
        let loading = self.loading;
        let known = self.modules.read(cx).installed();
        let heading = if loading {
            "正在读取服务器…"
        } else if known {
            "暂时无法连接套件"
        } else {
            "准备你的服务器"
        };
        let copy = if loading {
            "正在核对已安装的套件和本机清单。"
        } else if known {
            "请保留原有资料。可以重新读取清单，或检查已载入的套件。"
        } else if online {
            "安装服主套件后，就能新建服务器、接入已有世界或连接远程面板。"
        } else if local && cfg!(ylmcl_closed_beta) {
            "将服主版附带的 YLMCL-Server 套件 ZIP 拖到这里，无需解压。"
        } else if local {
            "选择签名的服主套件 ZIP 即可在本机开服。"
        } else {
            "这个版本没有配置套件验证公钥，无法载入本地签名包或在线安装。使用带套件支持的构建即可接入。"
        };
        let mut actions = ui::row().flex_wrap().gap_3();
        if online {
            actions = actions.child(
                Button::new("online-suite")
                    .primary()
                    .h(px(41.))
                    .label("获取官方套件")
                    .disabled(self.writing || loading)
                    .on_click(
                        cx.listener(|s, _, w, cx| crate::modules::Modules::show(&s.modules, w, cx)),
                    ),
            );
        }
        if local {
            actions = actions.child(
                Button::new("install-suite")
                    .when(online, |b| b.outline())
                    .when(!online, |b| b.primary())
                    .icon(ui::icon(Glyph::PackagePlus))
                    .label("载入服主套件")
                    .h(px(41.))
                    .disabled(self.writing || loading)
                    .tooltip("选择已签名的 ZIP。只有通过验证并且版本兼容，才会启用套件。")
                    .on_click(cx.listener(|s, _, _, cx| s.choose(Pick::Package, cx))),
            );
        } else {
            actions = actions.child(
                Button::new("return-to-player")
                    .primary()
                    .h(px(40.))
                    .label("返回玩家端")
                    .icon(ui::icon(Glyph::Gamepad2))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ToPlayer))),
            );
        }
        ui::column()
            .gap_5()
            .child(panorama(
                self,
                (width * 0.25).clamp(224., 350.),
                "YLMCL  /  服主套件",
                heading,
                copy,
            ))
            .child(
                actions.child(
                    Button::new("fleet-refresh")
                        .ghost()
                        .label("刷新清单")
                        .icon(ui::icon(Glyph::RefreshCw))
                        .disabled(self.writing || loading)
                        .on_click(
                            cx.listener(|s, _, _, cx| s.reload_fleet(s.selected.clone(), cx)),
                        ),
                ),
            )
            .child(ui::note(
                "切回玩家端不会停服。只有你明确接入后，套件才会管理指定的服务器。",
                cx,
            ))
    }
}
