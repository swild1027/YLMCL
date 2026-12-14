//! The settings route, not a second owner for game, download or shell state.
mod editor;
mod fields;
mod landscape;
mod maintenance;
mod media;
mod portable;
use crate::file_work::FileWork;
use crate::preferences::{self, BIOMES, Change, ColorMode, Preferences};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Look,
    Game,
    Window,
    Download,
    Maintenance,
    Storage,
}
use editor::Kind;
pub(crate) use editor::{Editor, LaunchOptionsSaved};
pub(crate) struct Workspace {
    prefs: Entity<preferences::Panel>,
    home_scene: Entity<crate::home_scene::HomeScene>,
    home_layout: Entity<crate::home_layout::Panel>,
    chrome: Entity<crate::player_chrome::Panel>,
    music: Entity<crate::music::Music>,
    notices: Entity<crate::notices::Panel>,
    _prefs: Subscription,
    svc: Arc<AppService>,
    rt: Handle,
    files: FileWork,
    data: PathBuf,
    tab: Tab,
    isolation: bool,
    community: bool,
    editors: Vec<(Kind, Entity<Editor>)>,
    extra: Option<Entity<maintenance::Tools>>,
    backup: Option<(Entity<portable::Panel>, Subscription)>,
    media_import: Option<Entity<media::Panel>>,
}
pub(crate) fn title(label: &'static str) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}
pub(crate) fn muted(label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}
pub(crate) fn section(cx: &App) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_3()
        .p(px(20.))
        .border_1()
        .border_color(cx.theme().border)
        .rounded(px(9.))
        .bg(cx.theme().secondary)
}
fn tab(label: &'static str, active: bool, cx: &App) -> Button {
    Button::new(label)
        .ghost()
        .accessibility_label(label)
        .h(px(40.))
        .rounded(px(0.))
        .p_0()
        .child(
            div()
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .border_b_2()
                .border_color(if active {
                    cx.theme().primary
                } else {
                    transparent_black()
                })
                .text_color(if active {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(label),
        )
}
impl Workspace {
    pub(crate) fn show_appearance(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Look;
        cx.notify();
    }

    pub(crate) fn show_game_defaults(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Game;
        self.isolation = false;
        cx.notify();
    }

    pub(crate) fn new(
        prefs: Entity<preferences::Panel>,
        home_scene: Entity<crate::home_scene::HomeScene>,
        home_layout: Entity<crate::home_layout::Panel>,
        chrome: Entity<crate::player_chrome::Panel>,
        music: Entity<crate::music::Music>,
        notices: Entity<crate::notices::Panel>,
        svc: Arc<AppService>,
        rt: Handle,
        files: FileWork,
        data: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub = cx.observe(&prefs, |_, _, cx| cx.notify());
        Self {
            prefs,
            home_scene,
            home_layout,
            chrome,
            music,
            notices,
            _prefs: sub,
            svc,
            rt,
            files,
            data,
            tab: Tab::Look,
            isolation: false,
            community: false,
            editors: Vec::new(),
            extra: None,
            backup: None,
            media_import: None,
        }
    }
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.extra {
            e.update(cx, |s, cx| s.leave(cx))
        }
    }
    pub(super) fn rebind(&mut self, cx: &mut Context<Self>) {
        self.leave(cx);
        for (_, e) in &self.editors {
            e.update(cx, |s, cx| {
                s.rebind();
                cx.notify()
            });
        }
    }
    fn appearance(&self, w: &Window, cx: &Context<Self>) -> Div {
        let p = *cx.global::<Preferences>();
        let busy = self.prefs.read(cx).busy;
        let narrow = w.viewport_size().width < px(870.);
        let columns = if w.viewport_size().width < px(710.) {
            2
        } else {
            3
        };
        let mut cards = div().flex().flex_col().gap_2();
        for row in BIOMES.chunks(columns) {
            let mut line = div().flex().gap_2();
            for &(biome, name) in row {
                let selected = p.biome == biome;
                let owner = self.prefs.clone();
                line = line.child(
                    Button::new(name)
                        .ghost()
                        .toggled(selected)
                        .accessibility_label(name)
                        .flex_1()
                        .min_w_0()
                        .h(px(104.))
                        .p(px(4.))
                        .border_1()
                        .border_color(if selected {
                            cx.theme().primary
                        } else {
                            cx.theme().border
                        })
                        .disabled(busy)
                        .rounded(px(6.))
                        .on_click(move |_, _, cx| {
                            owner.update(cx, |s, cx| s.save(Change::Biome(biome), cx))
                        })
                        .child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .h(px(62.))
                                        .w_full()
                                        .rounded(px(3.))
                                        .overflow_hidden()
                                        .child(landscape::preview(biome)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .items_center()
                                        .justify_between()
                                        .px_1()
                                        .child(name)
                                        .when(selected, |d| {
                                            d.child(
                                                Icon::from(assets::IconName::Check)
                                                    .text_color(cx.theme().primary),
                                            )
                                        }),
                                ),
                        ),
                );
            }
            cards = cards.child(line);
        }
        let mut modes = div().flex().max_w(px(580.)).gap_2();
        for (mode, label, glyph) in [
            (ColorMode::Dark, "深色", assets::IconName::Moon),
            (ColorMode::Light, "浅色", assets::IconName::Sun),
            (ColorMode::System, "跟随系统", assets::IconName::Monitor),
        ] {
            let owner = self.prefs.clone();
            let on = mode == p.color;
            modes = modes.child(
                Button::new(label)
                    .flex_1()
                    .h(px(36.))
                    .outline()
                    .icon(Icon::from(glyph))
                    .label(label)
                    .toggled(on)
                    .disabled(busy)
                    .when(on, |b| {
                        b.border_color(cx.theme().primary)
                            .text_color(cx.theme().primary)
                    })
                    .on_click(move |_, _, cx| {
                        owner.update(cx, |s, cx| s.save(Change::Theme(mode), cx))
                    }),
            );
        }
        let owner = self.prefs.clone();
        let visual_owner = self.prefs.clone();
        use preferences::Effects;
        let info = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!narrow, |d| d.w(relative(0.32)))
            .child(title("外观与动效"))
            .child(muted("显示模式和生物群系配色会立即应用。", cx));
        let controls = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_3()
            .child(modes)
            .child(
                div()
                    .mt_3()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("生物群系配色"),
            )
            .child(cards)
            .child(div().mt_2().font_weight(FontWeight::SEMIBOLD).child("界面特效"))
            .child(gpui_kit::component::radio::RadioGroup::new("visual-effects")
                .children(Effects::ALL.map(Effects::label))
                .selected_index(Effects::ALL.iter().position(|e| *e == p.effects))
                .disabled(busy)
                .on_change(move |i, _, cx| {
                    visual_owner.update(cx, |s,cx| s.save(Change::Effects(Effects::ALL[*i]),cx))
                }))
            .child(muted(if p.effects.rich(p.resources) {
                "完整效果保留光影与过渡。切换特效不改变缓存、下载或游戏画质。"
            } else {
                "轻量效果保留图片与状态反馈，减少光影并关闭过渡。"
            },cx))
            .child(
                div()
                    .mt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3()
                    .child(
                        Checkbox::new("reduce-motion")
                            .label("减少动态效果")
                            .checked(p.reduce_motion)
                            .disabled(busy)
                            .on_click(move |checked, _, cx| {
                                owner.update(cx, |s, cx| s.save(Change::Motion(*checked), cx))
                            }),
                    ),
            )
            .child(muted("只想保留静态光影时可勾选。系统关闭动画时始终减少动效。", cx))
            .children(
                self.prefs
                    .read(cx)
                    .error
                    .as_ref()
                    .map(|e| div().text_color(cx.theme().danger).child(e.clone())),
            );
        div()
            .w_full()
            .flex()
            .when(narrow, |d| d.flex_col())
            .gap_5()
            .pt_5()
            .child(info)
            .child(controls)
    }
    pub(crate) fn community_settings(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Download;
        self.community = true;
        cx.notify()
    }
    fn community_options(&self, cx: &Context<Self>) -> Div {
        use preferences::{CatalogSource as S, Naming as N};
        let pref = *cx.global::<Preferences>();
        let busy = self.prefs.read(cx).busy;
        let row = |label: &'static str, opts: Vec<(&'static str, bool, Change)>| {
            let items = opts.into_iter().map(|(label, on, change)| {
                let owner = self.prefs.clone();
                Button::new(label)
                    .outline()
                    .label(label)
                    .toggled(on)
                    .disabled(busy)
                    .when(on, |b| {
                        b.border_color(cx.theme().primary)
                            .text_color(cx.theme().primary)
                    })
                    .on_click(move |_, _, cx| owner.update(cx, |s, cx| s.save(change, cx)))
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(label)
                .child(div().flex().flex_wrap().gap_2().children(items))
        };
        let example = AppService::resource_install_name(
            "sodium-0.5.11.jar",
            pref.naming.label("钠").as_ref(),
            false,
        )
        .expect("static example");
        section(cx)
            .child(title("社区资源偏好"))
            .child(row(
                "默认浏览来源",
                [
                    (S::All, "全部来源"),
                    (S::Modrinth, "Modrinth"),
                    (S::CurseForge, "CurseForge"),
                ]
                .map(|(s, l)| (l, pref.catalog == s, Change::Catalog(s)))
                .to_vec(),
            ))
            .child(muted("下载中心已选过的类别会记住自己的来源组合。", cx))
            .child(row(
                "新下载文件命名",
                [
                    (N::Original, "保留原文件名"),
                    (N::Prefix, "项目名在前"),
                    (N::Suffix, "项目名在后"),
                ]
                .map(|(n, l)| (l, pref.naming == n, Change::Naming(n)))
                .to_vec(),
            ))
            .child(muted(format!("示例：{example}。已有文件不改名。"), cx))
            .child(row(
                "Mod 列表主标题",
                vec![
                    (
                        "优先 Mod 声明的名称",
                        !pref.mod_file_first,
                        Change::ModFileFirst(false),
                    ),
                    (
                        "优先磁盘文件名",
                        pref.mod_file_first,
                        Change::ModFileFirst(true),
                    ),
                ],
            ))
            .children(self.prefs.read(cx).error.clone())
    }
    fn editor(&mut self, kind: Kind, cx: &mut Context<Self>) -> Entity<Editor> {
        if let Some((_, e)) = self.editors.iter().find(|(k, _)| *k == kind) {
            return e.clone();
        }
        let e = cx.new(|cx| Editor::new(kind.clone(), self.svc.clone(), self.rt.clone(), cx));
        self.editors.push((kind, e.clone()));
        e
    }
    fn extra(&mut self, cx: &mut Context<Self>) -> Entity<maintenance::Tools> {
        self.extra
            .get_or_insert_with(|| {
                cx.new(|_| {
                    maintenance::Tools::new(self.svc.clone(), self.rt.clone(), self.data.clone())
                })
            })
            .clone()
    }

    fn backup(&mut self, cx: &mut Context<Self>) -> Entity<portable::Panel> {
        self.backup
            .get_or_insert_with(|| {
                let panel = cx.new(|_| {
                    portable::Panel::new(
                        self.svc.clone(),
                        self.files.clone(),
                        self.prefs.clone(),
                        portable::Workbench {
                            layout: self.home_layout.clone(),
                            scene: self.home_scene.clone(),
                            chrome: self.chrome.clone(),
                            music: self.music.clone(),
                            notices: self.notices.clone(),
                        },
                        self.data.clone(),
                    )
                });
                let sub = cx.subscribe(&panel, |s: &mut Self, _, _: &portable::Applied, cx| {
                    for (_, editor) in &s.editors {
                        editor.update(cx, |editor, cx| editor.refresh_unchanged(cx));
                    }
                    if let Some(tools) = &s.extra {
                        tools.update(cx, |tools, cx| tools.refresh_locations(cx));
                    }
                });
                (panel, sub)
            })
            .0
            .clone()
    }
}
impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut nav = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .pb_2();
        for (t, l) in [
            (Tab::Look, "外观"),
            (Tab::Game, "游戏默认值"),
            (Tab::Window, "启动器窗口"),
            (Tab::Download, "下载"),
            (Tab::Storage,"存储中心"),
            (Tab::Maintenance, "通知与维护"),
        ] {
            nav = nav.child(
                tab(l, self.tab == t, cx).on_click(cx.listener(move |s, _, w, cx| {
                    if s.tab != t {
                        if let Some(x) = &s.extra {
                            x.update(cx, |v, cx| v.leave(cx))
                        }
                        if s.tab==Tab::Storage {
                            for (_,editor) in &s.editors {editor.update(cx,|e,cx|e.refresh_unchanged(cx));}
                        }
                        if t == Tab::Maintenance {
                            s.notices.update(cx, |n, cx| n.prepare(w, cx));
                        }
                        s.tab = t;
                        cx.notify()
                    }
                })),
            );
        }
        let mut body = div()
            .size_full()
            .min_h_0()
            .max_w(px(1120.))
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(29.))
                    .font_weight(FontWeight::BOLD)
                    .child("设置"),
            )
            .child(nav);
        match self.tab {
            Tab::Look => body.child(
                div()
                    .id("appearance-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(div().w_full().flex().flex_col().gap_4()
                        .child(section(cx).child(self.home_scene.clone()))
                        .child(self.home_layout.clone())
                        .child(section(cx).child(self.music.clone()))
                        .child(self.chrome.clone())
                        .child(self.appearance(w, cx))),
            ),
            Tab::Window => body.child(
                div()
                    .id("window-settings-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(section(cx).child(self.prefs.clone())),
            ),
            Tab::Storage=>{
                let e=self.extra(cx);
                e.update(cx,|s,cx|s.locations(cx));
                body.child(div().id("storage-scroll").min_h_0().flex_1().overflow_y_scroll().child(e))
            }
            Tab::Maintenance => {
                let backup = self.backup(cx);
                let media = self
                    .media_import
                    .get_or_insert_with(|| {
                        cx.new(|_| {
                            media::Panel::new(
                                self.data.clone(),
                                self.files.clone(),
                                self.home_scene.clone(),
                                self.music.clone(),
                            )
                        })
                    })
                    .clone();
                body.child(
                    div()
                        .id("maintenance-scroll")
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(self.notices.clone())
                                .child(backup)
                                .child(media),
                        ),
                )
            }
            Tab::Game | Tab::Download => {
                let game = self.tab == Tab::Game;
                let sub = if game { self.isolation } else { self.community };
                let mut line = div().flex().gap_1();
                for (alt, label) in if game {
                    [(false, "运行条件"), (true, "游戏隔离")]
                } else {
                    [(false, "下载偏好"), (true, "社区与凭据")]
                } {
                    line = line.child(tab(label, sub == alt, cx).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if game {
                                s.isolation = alt
                            } else {
                                if !alt && let Some(e) = &s.extra {
                                    e.update(cx, |v, cx| v.leave(cx))
                                };
                                s.community = alt
                            }
                            cx.notify()
                        },
                    )));
                }
                body = body.child(line);
                if !game && sub {
                    let e = self.extra(cx);
                    e.update(cx, |s, cx| s.credentials(w, cx));
                    body.child(
                        div()
                            .id("community-settings-scroll")
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(self.community_options(cx))
                                    .child(e),
                            ),
                    )
                } else {
                    body.child(div().flex_1().min_h_0().child(self.editor(
                        if game && sub {
                            Kind::Isolation
                        } else if game {
                            Kind::Game
                        } else {
                            Kind::Downloads
                        },
                        cx,
                    )))
                }
            }
        }
    }
}
