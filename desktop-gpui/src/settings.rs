//! The settings route, not a second owner for game, download or shell state.
mod editor;
mod fields;
mod landscape;
mod maintenance;
mod media;
mod portable;
mod thanks;
use crate::preferences::{self, BIOMES, Change, ColorMode, Preferences};
use crate::{file_work::FileWork, ui};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    assets::IconName as Glyph,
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
pub(crate) enum Tab {
    Look,
    Scene,
    Backup,
    Game,
    Window,
    Download,
    Maintenance,
    Storage,
}
#[derive(Clone,Copy,Default,PartialEq)]
pub(crate) enum SceneLead {#[default] Artwork, Layout, Music}
use editor::Kind;
pub(crate) use editor::{Editor, LaunchOptionsSaved};
/// Route state only. Forms and their undo histories stay with their owners.
/// Never restore a pending cleanup, credential or destructive confirmation.
#[derive(Clone, Copy)]
pub(crate) struct Location {
    tab: Tab,
    isolation: bool,
    community: bool,
    lead: SceneLead,
    media_first: bool,
    offset: Point<Pixels>,
}

pub(crate) struct Workspace {
    owner: WeakEntity<crate::Desktop>,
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
    community_scroll: ScrollHandle,
    pages: [ScrollHandle; Tab::ALL.len()],
    editors: Vec<(Kind, Entity<Editor>)>,
    extra: Option<Entity<maintenance::Tools>>,
    backup: Option<(Entity<portable::Panel>, Subscription)>,
    media_import: Option<Entity<media::Panel>>,
    media_first: bool,
    scene_lead:SceneLead,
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
    ui::panel(cx)
}

impl Tab {
    const ALL: [Tab; 8] = [
        Self::Look,
        Self::Scene,
        Self::Window,
        Self::Game,
        Self::Download,
        Self::Storage,
        Self::Maintenance,
        Self::Backup,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Look => "外观",
            Self::Scene => "首页与音乐",
            Self::Window => "启动器窗口",
            Self::Game => "游戏默认值",
            Self::Download => "下载",
            Self::Storage => "存储中心",
            Self::Maintenance => "通知与维护",
            Self::Backup => "迁移与重置",
        }
    }
    fn glyph(self) -> Glyph {
        match self {
            Self::Look => Glyph::Palette,
            Self::Scene => Glyph::Gamepad2,
            Self::Window => Glyph::Monitor,
            Self::Game => Glyph::SlidersHorizontal,
            Self::Download => Glyph::Download,
            Self::Storage => Glyph::HardDrive,
            Self::Maintenance => Glyph::Bell,
            Self::Backup => Glyph::ArchiveRestore,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Look => "外观与动效",
            Self::Scene => "首页与音乐",
            Self::Window => "窗口与资源使用",
            Self::Download => "下载与来源",
            Self::Maintenance => "更新与通知",
            _ => self.name(),
        }
    }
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
    fn section_scroll(&self, cx: &App) -> Option<ScrollHandle> {
        let kind = match self.tab {
            Tab::Download if self.community => return Some(self.community_scroll.clone()),
            Tab::Download => Kind::Downloads,
            Tab::Game if self.isolation => Kind::Isolation,
            Tab::Game => Kind::Game,
            _ => return Some(self.pages[self.tab as usize].clone()),
        };
        self.editors
            .iter()
            .find(|(k, _)| k == &kind)
            .map(|(_, e)| e.read(cx).scroll.clone())
    }

    pub(crate) fn location(&self, cx: &App) -> Location {
        Location {
            tab: self.tab,
            isolation: self.isolation,
            community: self.community,
            lead: self.scene_lead,
            media_first: self.media_first,
            offset: self
                .section_scroll(cx)
                .map(|s| s.offset())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn restore_location(
        &mut self,
        location: Location,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(location.tab, w, cx);
        match location.tab {
            Tab::Game => self.isolation = location.isolation,
            Tab::Download => self.community = location.community,
            Tab::Scene => self.scene_lead = location.lead,
            Tab::Backup => self.media_first = location.media_first,
            _ => {}
        }
        if let Some(scroll) = self.section_scroll(cx) {
            scroll.set_offset(location.offset);
        }
        cx.notify();
    }

    pub(crate) fn focus_scene(&mut self,lead:SceneLead,w:&mut Window,cx:&mut Context<Self>){
        self.select(Tab::Scene,w,cx);
        self.scene_lead=lead;
        cx.notify();
    }

    pub(crate) fn show_appearance(&mut self, cx: &mut Context<Self>) {
        self.scene_lead=SceneLead::Artwork;
        self.tab = Tab::Scene;
        cx.notify();
    }

    pub(crate) fn select(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        if let Some(extra) = &self.extra {
            extra.update(cx, |e, cx| e.leave(cx));
        }
        if self.tab == Tab::Storage {
            for (_, editor) in &self.editors {
                editor.update(cx, |e, cx| e.refresh_unchanged(cx));
            }
        }
        if tab == Tab::Maintenance {
            self.notices.update(cx, |n, cx| n.prepare(w, cx));
        }
        self.tab = tab;
        cx.notify()
    }

    pub(crate) fn review_locations(&mut self,area:ylmcl_app::storage_center::Area,w:&mut Window,cx:&mut Context<Self>){
        self.select(Tab::Storage,w,cx);
        self.extra(cx).update(cx,|e,cx|e.review_locations(area,cx));
        cx.notify();
    }

    pub(crate) fn show_game_defaults(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Game;
        self.isolation = false;
        cx.notify();
    }

    pub(crate) fn new(
        desktop: &crate::Desktop,
        owner: WeakEntity<crate::Desktop>,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub = cx.observe(&desktop.settings, |_, _, cx| cx.notify());
        Self {
            owner,
            prefs: desktop.settings.clone(),
            home_scene: desktop.home_scene.clone(),
            home_layout: desktop.home_layout.clone(),
            chrome: desktop.chrome.clone(),
            music: desktop.music.clone(),
            notices: desktop.notices.clone(),
            _prefs: sub,
            svc: desktop.service.clone(),
            rt: desktop.runtime.clone(),
            files: desktop.files.clone(),
            data: desktop.data.clone(),
            tab: Tab::Look,
            isolation: false,
            community: false,
            community_scroll: ScrollHandle::new(),
            pages: std::array::from_fn(|_| ScrollHandle::new()),
            editors: Vec::new(),
            extra: None,
            backup: None,
            media_import: None,
            media_first: false,
            scene_lead:SceneLead::Artwork,
        }
    }
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.scene_lead=SceneLead::Artwork;
        self.media_first=false;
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
        let narrow = w.viewport_size().width < px(1090.);
        let columns = 3;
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
                        .h(px(if narrow { 96. } else { 114. }))
                        .p(px(4.))
                        .border_1()
                        .border_color(if selected {
                            cx.theme().primary
                        } else {
                            cx.theme().border
                        })
                        .disabled(busy)
                        .rounded(px(12.))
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
                                        .h(px(if narrow { 55. } else { 71. }))
                                        .w_full()
                                        .relative()
                                        .rounded(px(8.))
                                        .overflow_hidden()
                                        .child(landscape::preview(biome))
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .justify_end()
                                                .pr_3()
                                                .items_center()
                                                .child(
                                                    img(crate::art::island(
                                                        [0, 2, 3, 1, 4, 5][biome as usize],
                                                    ))
                                                    .size(px(if narrow { 51. } else { 68. }))
                                                    .object_fit(ObjectFit::Contain),
                                                ),
                                        ),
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
        let rich = p.effects.rich(p.resources);
        ui::column().gap_4()
            .child(ui::panel(cx)
                .child(ui::toolbar().child(ui::section("显示模式"))
                       .child(modes.min_w(px(286.)).flex_1()))
                .child(ui::row().pt_2().child(ui::section("生物群系"))
                    .child(ui::note("选择后立即应用",cx)))
                .child(cards))
            .child(ui::panel(cx)
                .child(ui::row().child(ui::section("界面特效"))
                    .child(ui::explain("effects-guide","界面特效",
                        "轻量模式减少光影和过渡，完整模式保留所有层次。人物仍会跟随窗内鼠标。",
                        "跟随资源档位时，节约使用轻量，均衡和性能使用完整。系统或你选择的减少动态效果始终优先。不会改动游戏画质。",cx))
                    .child(div().flex_1())
                    .child(ui::tag(if rich {"完整光影"}else{"轻量光影"},cx.theme().primary)))
                .child(gpui_kit::component::radio::RadioGroup::horizontal("visual-effects")
                    .children(Effects::ALL.map(Effects::label))
                    .selected_index(Effects::ALL.iter().position(|e|*e==p.effects)).disabled(busy)
                    .on_change(move|i,_,cx|visual_owner.update(cx,|s,cx|s.save(Change::Effects(Effects::ALL[*i]),cx))))
                .child(muted(if p.effects==Effects::Automatic{
                    format!("当前资源档位为「{}」，可在「启动器窗口」中更改。",p.resources.label())
                }else{"单独设置界面效果，保持现有资源档位和游戏画质。".to_owned()},cx))
                .child(Checkbox::new("reduce-motion").label("减少动态效果").checked(p.reduce_motion)
                    .disabled(busy).on_click(move|checked,_,cx|owner.update(cx,|s,cx|s.save(Change::Motion(*checked),cx))))
                .child(muted("停止人物跟随和界面过渡。系统关闭动画时也会生效。",cx)))
            .children(self.prefs.read(cx).error.as_ref().map(|e|ui::message(e.clone(),true,cx)))
    }
    pub(crate) fn community_settings(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Download;
        self.community = true;
        self.community_scroll.scroll_to_bottom();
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
    pub(crate) fn refresh_storage(&mut self,cx:&mut Context<Self>){
        if let Some(tools)=&self.extra{
            tools.update(cx,|t,cx|t.refresh_locations(cx));
        }
    }
    fn extra(&mut self, cx: &mut Context<Self>) -> Entity<maintenance::Tools> {
        self.extra
            .get_or_insert_with(|| {
                cx.new(|_| {
                    maintenance::Tools::new(
                        self.svc.clone(),
                        self.rt.clone(),
                        self.data.clone(),
                        self.owner.clone(),
                    )
                })
            })
            .clone()
    }

    fn media(&mut self,cx:&mut Context<Self>)->Entity<media::Panel>{
        self.media_import.get_or_insert_with(||cx.new(|_|media::Panel::new(
            self.data.clone(),self.files.clone(),self.home_scene.clone(),self.music.clone()
        ))).clone()
    }

    pub(crate) fn dropped_backup(&mut self,path:PathBuf,is_media:bool,w:&mut Window,cx:&mut Context<Self>){
        self.select(Tab::Backup,w,cx);
        self.media_first=is_media;
        let accepted=if is_media{
            self.media(cx).update(cx,|s,cx|s.receive(path,cx))
        }else{
            self.backup(cx).update(cx,|s,cx|s.receive(path,w,cx))
        };
        if !accepted{w.push_notification("请先处理当前迁移预览，再拖入新文件。",cx)}
        cx.notify();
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
        let narrow = w.viewport_size().width < px(1080.);
        let theme = cx.theme();
        let mut nav = ui::column()
            .w(px(if narrow { 164. } else { 193. }))
            .h_full()
            .flex_shrink_0()
            .pr(px(if narrow { 12. } else { 24. }))
            .gap(px(5.))
            .border_r_1()
            .border_color(theme.border.opacity(0.7))
            .child(ui::heading("设置").pl_2().mb(px(15.)));
        for tab in Tab::ALL {
            if matches!(tab, Tab::Game | Tab::Maintenance) {
                nav = nav.child(div().h(px(1.)).bg(theme.border.opacity(0.7)).mx_2().my_2());
            }
            let selected = tab == self.tab;
            nav = nav.child(
                Button::new(tab.name())
                    .ghost()
                    .accessibility_label(tab.name())
                    .toggled(selected)
                    .w_full()
                    .h(px(43.))
                    .px_3()
                    .rounded(px(10.))
                    .when(selected, |b| b.bg(theme.accent))
                    .child(
                        ui::row()
                            .w_full()
                            .gap_3()
                            .text_color(if selected {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(
                                ui::icon(tab.glyph())
                                    .when(selected, |i| i.text_color(theme.primary)),
                            )
                            .child(tab.name()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.select(tab, w, cx))),
            );
        }
        let mut body = ui::column()
            .min_h_0()
            .flex_1()
            .max_w(px(1160.))
            .h_full()
            .gap_4()
            .child(
                ui::toolbar()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(24.))
                            .line_height(px(36.))
                            .child(self.tab.title()),
                    )
                    .child(ui::row().flex_wrap()
                        .when(self.tab == Tab::Maintenance, |d| d.child(thanks::button()))
                        .child(Button::new("find-setting")
                            .ghost()
                            .icon(ui::icon(Glyph::Search))
                            .label("快速前往")
                            .tooltip("通过关键词查找功能 · Ctrl+K")
                            .on_click(cx.listener(|_, _, w, cx| {
                                w.dispatch_action(Box::new(crate::navigation::QuickGo), cx)
                            }))),
                    ),
            );
        let content = match self.tab {
            Tab::Look => body.child(
                div()
                    .id("appearance-scroll")
                    .track_scroll(&self.pages[self.tab as usize])
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .pb_3()
                    .child(self.appearance(w, cx)),
            ),
            Tab::Scene => body.child(
                div()
                    .id("home-settings-scroll")
                    .track_scroll(&self.pages[self.tab as usize])
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .pb_3()
                    .child(
                        ui::column().w_full().gap_4()
                            .when(self.scene_lead==SceneLead::Music, |d|d.child(section(cx).child(self.music.clone())))
                            .when(self.scene_lead==SceneLead::Layout, |d|d.child(self.home_layout.clone()))
                            .child(section(cx).child(self.home_scene.clone()))
                            .when(self.scene_lead!=SceneLead::Layout,|d|d.child(self.home_layout.clone()))
                            .child(self.chrome.clone())
                            .when(self.scene_lead!=SceneLead::Music,|d|d.child(section(cx).child(self.music.clone()))),
                    ),
            ),
            Tab::Window => body.child(
                div()
                    .id("window-settings-scroll")
                    .track_scroll(&self.pages[self.tab as usize])
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(section(cx).child(self.prefs.clone())),
            ),
            Tab::Storage => {
                let e = self.extra(cx);
                e.update(cx, |s, cx| s.locations(cx));
                body.child(
                    div()
                        .id("storage-scroll")
                        .track_scroll(&self.pages[self.tab as usize])
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(e),
                )
            }
            Tab::Maintenance => body.child(
                div()
                    .id("announcements-scroll")
                    .track_scroll(&self.pages[self.tab as usize])
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(self.notices.clone()),
            ),
            Tab::Backup => {
                let backup = self.backup(cx);
                let media = self.media(cx);
                let content=div().flex().flex_col().gap_3();
                let content=if self.media_first{content.child(media).child(backup)}else{content.child(backup).child(media)};
                body.child(
                    div()
                        .id("maintenance-scroll")
                        .track_scroll(&self.pages[self.tab as usize])
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(content),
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
                                if alt {s.community_scroll.set_offset(point(px(0.),px(0.)))}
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
                            .track_scroll(&self.community_scroll)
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
        };
        div()
            .size_full()
            .min_h_0()
            .flex()
            .justify_center()
            .gap(px(if narrow { 17. } else { 32. }))
            .child(nav)
            .child(content)
    }
}
