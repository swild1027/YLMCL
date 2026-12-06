mod artwork;
mod confirmation;
mod detail;
mod project;
mod tools;
use crate::{
    Desktop, Page,
    picker::{self, Choice, Confirm, Field, Picker},
    player::Row,
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::sync::Arc;
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    AcquisitionCategory as Cat, PageRequest, ResourceFile, ResourceFilesResponse, ResourceProject,
    ResourceQuery, ResourceQueryResult, ResourceSource,
};
const SECTIONS: [(Cat, &str, &str); 3] = [
    (Cat::Modpack, "整合包", "从一套完整配置开始"),
    (Cat::Mod, "模组", "扩展玩法与游戏机制"),
    (Cat::ResourcePack, "材质包", "改变方块与物品的外观"),
];
pub fn items() -> [Arc<Image>; 5] {
    [
        include_bytes!(concat!(env!("OUT_DIR"), "/modpack.svg")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/mod.svg")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/resourcepack.svg")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/shader.svg")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/datapack.svg")).as_slice(),
    ]
    .map(|b| Arc::new(Image::from_bytes(ImageFormat::Svg, b.to_vec())))
}
impl Desktop {
    pub(crate) fn resource_links(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let rule = t.border.opacity(0.78);
        let mut strip = div()
            .flex()
            .when(width < 750., |d| d.flex_col())
            .border_y_1()
            .border_color(rule)
            .rounded(px(9.))
            .overflow_hidden();
        for (i, (category, label, blurb)) in SECTIONS.into_iter().enumerate() {
            let row = Button::new(label)
                .ghost()
                .accessibility_label(format!("探索{label}"))
                .w_full()
                .h(px(76.))
                .p_0()
                .rounded_none()
                .child(
                    div()
                        .size_full()
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(
                            img(self.resource_art[i].clone())
                                .size(px(32.))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap(px(3.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(t.muted_foreground)
                                        .child(blurb),
                                ),
                        )
                        .child(
                            Icon::from(IconName::ChevronRight)
                                .size(px(15.))
                                .text_color(t.muted_foreground),
                        ),
                )
                .on_click(cx.listener(move |s, _, w, cx| s.open_resources(category, w, cx)));
            strip = strip.child(
                div()
                    .min_w_0()
                    .when(width >= 750., |d| d.flex_1())
                    .when(i > 0, |d| {
                        d.when(width >= 750., |d| d.border_l_1())
                            .when(width < 750., |d| d.border_t_1())
                            .border_color(rule)
                    })
                    .child(row),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .h(px(38.))
                    .flex()
                    .items_center()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("探索资源"),
            )
            .child(strip)
    }
    fn open_resources(&mut self, cat: Cat, w: &mut Window, cx: &mut Context<Self>) {
        self.center_scope = self
            .shelf
            .as_ref()
            .and_then(|s| s.current())
            .filter(|r| r.instance.installed)
            .cloned();
        self.browse_category(cat, w, cx)
    }
    pub(crate) fn browse_category(&mut self, cat: Cat, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Resources
            && self
                .resources
                .as_ref()
                .is_some_and(|r| r.read(cx).category == cat)
        {
            return;
        }
        if self.page == Page::Resources {
            self.remember_visit(cx)
        } else {
            self.before_page(Page::Resources, cx)
        }
        self.leave_catalog(cx);
        self.leave_java(cx);
        self.leave_transfers(cx);
        let target = self.center_scope.clone();
        let owner = cx.weak_entity();
        self.resources = Some(cx.new(|cx| {
            Resources::new(
                cat,
                (target, self.center_source.clone()),
                self.service.clone(),
                self.runtime.clone(),
                owner,
                w,
                cx,
            )
        }));
        self.page = Page::Resources;
        cx.notify()
    }
}
#[derive(Default)]
struct Lane {
    items: Vec<ResourceProject>,
    busy: bool,
    more: bool,
    offset: u32,
    error: Option<String>,
    empty: Option<String>,
}
const SOURCES: [ResourceSource; 2] = [ResourceSource::Modrinth, ResourceSource::CurseForge];
const SOURCE_LABELS: [&str; 2] = ["Modrinth", "CurseForge"];
pub struct Resources {
    pub(crate) category: Cat,
    pub(crate) scope: Option<Row>,
    service: Arc<AppService>,
    rt: Handle,
    owner: WeakEntity<Desktop>,
    text: Entity<InputState>,
    source: Picker,
    source_id: String,
    matching: bool,
    query: String,
    serial: u64,
    lanes: [Lane; 2],
    order: Vec<(usize, usize)>,
    bookmarks: Vec<ResourceProject>,
    saved_only: bool,
    bookmark_busy: bool,
    bookmark_error: Option<String>,
    note: Option<String>,
    _subs: Vec<Subscription>,
    project: Option<ResourceProject>,
    loader: Picker,
    loader_id: String,
    world: Picker,
    world_id: Option<String>,
    worlds: Result<Vec<String>, String>,
    world_loading: bool,
    world_epoch: u64,
    game_java: Entity<InputState>,
    installer_java: Entity<InputState>,
    window: AnyWindowHandle,
    art: Entity<artwork::Gallery>,
    fallback: Arc<Image>,
    scroll: ScrollHandle,
    saved_position: Point<Pixels>,
    return_row: Option<(String, FocusHandle)>,
    back: FocusHandle,

    game: Picker,
    game_id: Option<String>,
    files: Option<ResourceFilesResponse>,
    files_error: Option<String>,
    file_busy: bool,
    file_epoch: u64,
    chosen: Option<ResourceFile>,
    delivery: Option<detail::Delivery>,
    destination: Picker,
    target_id: Option<String>,
    name: Entity<InputState>,
    installing: bool,
}
fn caption(c: Cat) -> &'static str {
    crate::download_center::label(c)
}
impl Resources {
    fn new(
        category: Cat,
        origin: (Option<Row>, String),
        service: Arc<AppService>,
        rt: Handle,
        owner: WeakEntity<Desktop>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (scope, source_id) = origin;
        let text = cx.new(|cx| InputState::new(w, cx).placeholder("搜索中文或英文名称"));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("新实例名称"));
        let source = picker::new(w, cx);
        let game = picker::new(w, cx);
        let destination = picker::new(w, cx);

        picker::sync(
            &source,
            vec![
                Choice::new("all", "全部", ""),
                Choice::new("modrinth-v2", "Modrinth", ""),
                Choice::new("curseforge-v1", "CurseForge", ""),
            ],
            Some(&source_id),
            w,
            cx,
        );
        let loader = picker::new(w, cx);
        let world = picker::new(w, cx);
        let game_java = cx.new(|cx| InputState::new(w, cx).placeholder("自动选择游戏 Java"));
        let installer_java = cx.new(|cx| InputState::new(w, cx).placeholder("按安装要求选择 Java"));
        let art = artwork::shared(rt.clone(), cx);
        let fallback = items()[match category {
            Cat::Mod => 1,
            Cat::Modpack => 0,
            Cat::ResourcePack => 2,
            Cat::ShaderPack => 3,
            Cat::DataPack => 4,
            _ => unreachable!(),
        }]
        .clone();
        let subs = vec![
            cx.subscribe(&name, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.observe(&art, |_, _, cx| cx.notify()),
            cx.subscribe(&loader, |s: &mut Self, _, Confirm(id): &Confirm, cx| {
                s.loader_id = id.clone();
                s.read_files(0, cx)
            }),
            cx.subscribe(&world, |s: &mut Self, _, Confirm(id): &Confirm, cx| {
                s.world_id = Some(id.clone());
                cx.notify()
            }),
            cx.subscribe(&text, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    s.search(cx)
                }
            }),
            cx.subscribe(&source, |s, _, Confirm(id): &Confirm, cx| {
                s.source_id = id.clone();
                let _ = s.owner.update(cx, |o, _| o.center_source = id.clone());
                s.search(cx)
            }),
            cx.subscribe(&game, |s, _, Confirm(id): &Confirm, cx| {
                s.game_id = Some(id.clone());
                s.loader_id.clear();
                s.read_files(0, cx)
            }),
            cx.subscribe(&destination, |s, _, Confirm(id): &Confirm, cx| {
                s.target_id = Some(id.clone());
                s.read_worlds(cx);
                cx.notify()
            }),
        ];
        let matching = scope.is_some() && category != Cat::Modpack;
        let mut s = Self {
            category,
            scope,
            service,
            rt,
            owner,
            text,
            source,
            source_id,
            matching,
            query: String::new(),
            serial: 0,
            lanes: Default::default(),
            order: vec![],
            bookmarks: vec![],
            saved_only: false,
            bookmark_busy: false,
            bookmark_error: None,
            note: None,
            _subs: subs,
            project: None,
            loader,
            loader_id: String::new(),
            world,
            world_id: None,
            worlds: Ok(vec![]),
            world_loading: false,
            world_epoch: 0,
            game_java,
            installer_java,
            window: w.window_handle(),
            art,
            fallback,
            scroll: ScrollHandle::new(),
            saved_position: Default::default(),
            return_row: None,
            back: cx.focus_handle(),

            game,
            game_id: None,
            files: None,
            files_error: None,
            file_busy: false,
            file_epoch: 0,
            chosen: None,
            delivery: None,
            destination,
            target_id: None,
            name,
            installing: false,
        };
        s.bookmark(None, cx);
        s.search(cx);
        s
    }
    pub(crate) fn use_source(&mut self, source: &str, cx: &mut Context<Self>) {
        if self.source_id != source {
            self.source_id = source.into();
            self.search(cx)
        }
    }
    fn search(&mut self, cx: &mut Context<Self>) {
        self.serial += 1;
        self.query = self.text.read(cx).value().trim().to_string();
        self.lanes = Default::default();
        self.order.clear();
        self.scroll.set_offset(point(px(0.), px(0.)));
        for (ix, src) in SOURCES.iter().enumerate() {
            if self.source_id == "all" || self.source_id == src.id() {
                self.load_lane(ix, cx)
            }
        }
        cx.notify()
    }
    fn load_lane(&mut self, ix: usize, cx: &mut Context<Self>) {
        let lane = &mut self.lanes[ix];
        if lane.busy {
            return;
        }
        let serial = self.serial;
        lane.busy = true;
        lane.error = None;
        let scope = self.scope.as_ref().filter(|_| self.matching);
        let limit = if self.source_id == "all" { 10 } else { 20 };
        let query = ResourceQuery {
            source: SOURCES[ix],
            category: self.category,
            search: self.query.clone(),
            game_version: scope.and_then(|r| r.instance.game_version().map(str::to_owned)),
            loader: scope.filter(|_| self.category == Cat::Mod).and_then(|r| {
                r.instance
                    .components
                    .iter()
                    .find(|c| c.id != "game")
                    .map(|c| c.id.clone())
            }),
            page: PageRequest {
                offset: lane.offset,
                limit,
            },
        };
        let service = self.service.clone();
        let task = self
            .rt
            .spawn(async move { service.search_resources(query).await });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.serial != serial {
                    return;
                }
                let lane = &mut s.lanes[ix];
                lane.busy = false;
                match r {
                    Ok(ResourceQueryResult {
                        items,
                        page,
                        empty_reason,
                        ..
                    }) => {
                        lane.more = page.has_more;
                        lane.offset = page.offset.saturating_add(page.limit);
                        lane.empty = empty_reason;
                        for p in items {
                            s.art.update(cx, |a, cx| a.want(p.icon_url.as_deref(), cx));
                            if !lane.items.iter().any(|x| x.project_id == p.project_id) {
                                s.order.push((ix, lane.items.len()));
                                lane.items.push(p)
                            }
                        }
                    }
                    Err(e) => lane.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn bookmark(&mut self, change: Option<(ResourceProject, bool)>, cx: &mut Context<Self>) {
        if self.bookmark_busy {
            return;
        }
        self.bookmark_busy = true;
        self.bookmark_error = None;
        let s = self.service.clone();
        let category = self.category;
        let scope = self.scope.as_ref().map(|r| r.instance.id.clone());
        let task = self.rt.spawn_blocking(move || {
            if let Some((p, value)) = change {
                s.set_resource_bookmark(scope.as_deref(), category, p, value)?
            }
            s.resource_bookmarks(scope.as_deref(), category)
        });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.bookmark_busy = false;
                match r {
                    Ok(items) => {
                        s.art.update(cx, |a, cx| {
                            for p in &items {
                                a.want(p.icon_url.as_deref(), cx)
                            }
                        });
                        s.bookmarks = items
                    }
                    Err(e) => s.bookmark_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn result_row(&self, p: &ResourceProject, cx: &Context<Self>) -> Div {
        let title = p.localized_title.as_ref().unwrap_or(&p.title).clone();
        let key = format!("{}:{}", p.source_id, p.project_id);
        let sub_title = p
            .localized_title
            .as_ref()
            .filter(|name| *name != &p.title)
            .map(|_| p.title.clone());
        let tags = crate::catalog::facts::tags(&p.categories);
        let range = detail::game_range(&p.game_versions);
        let item = p.clone();
        let save = p.clone();
        let saved = self
            .bookmarks
            .iter()
            .any(|x| x.source_id == p.source_id && x.project_id == p.project_id);
        div()
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                Button::new(SharedString::from(key.clone()))
                    .ghost()
                    .accessibility_label(format!("查看项目：{title}"))
                    .min_w_0()
                    .flex_1()
                    .h(px(94.))
                    .justify_start()
                    .when_some(
                        self.return_row.as_ref().filter(|(k, _)| k == &key),
                        |b, (_, f)| b.track_focus(f),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                img(self
                                    .art
                                    .read(cx)
                                    .image(p.icon_url.as_deref(), &self.fallback))
                                .size(px(46.))
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(7.)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .items_start()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title)
                                            .children(sub_title.map(|original| {
                                                div()
                                                    .ml_2()
                                                    .text_sm()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(original)
                                            }))
                                            .flex()
                                            .items_center(),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(p.summary.clone().unwrap_or_default()),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .gap(px(12.))
                                            .text_size(px(12.5))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(range)
                                            .child(format!(
                                                "{} 次下载",
                                                crate::catalog::facts::count(p.downloads)
                                            ))
                                            .child(format!(
                                                "更新于 {}",
                                                p.updated_at
                                                    .as_deref()
                                                    .and_then(|v| v.get(..10))
                                                    .unwrap_or("—")
                                            ))
                                            .child(if p.source_id == SOURCES[0].id() {
                                                SOURCE_LABELS[0]
                                            } else {
                                                SOURCE_LABELS[1]
                                            }),
                                    )
                                    .when(!tags.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .gap(px(5.))
                                                .overflow_hidden()
                                                .children(tags.into_iter().map(|tag| {
                                                    div()
                                                        .px(px(5.))
                                                        .rounded(px(3.))
                                                        .bg(cx.theme().secondary)
                                                        .text_sm()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(tag)
                                                })),
                                        )
                                    }),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.saved_only {
                            s.saved_only = false;
                            w.close_dialog(cx)
                        }
                        s.open_project(item.clone(), w, cx)
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("save-{key}")))
                    .ghost()
                    .accessibility_label(format!(
                        "{}：{}",
                        if saved { "取消收藏" } else { "想试试" },
                        save.localized_title.as_ref().unwrap_or(&save.title)
                    ))
                    .label(if saved { "取消收藏" } else { "想试试" })
                    .disabled(self.bookmark_busy)
                    .on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.bookmark(Some((save.clone(), !saved)), cx)
                        }),
                    ),
            )
    }
}
impl Resources {
    fn results(&self, cx: &Context<Self>) -> Div {
        let label = caption(self.category);
        let muted = cx.theme().muted_foreground;
        let mut page = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::BOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                Button::new("saved-resources")
                                    .ghost()
                                    .label("想试试")
                                    .accessibility_label(format!("想试试的{label}"))
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.saved_only = true;
                                        s.bookmark(None, cx);
                                        s.overlay(true, w, cx)
                                    })),
                            )
                            .child(
                                Button::new("resource-tools")
                                    .ghost()
                                    .icon(Icon::from(IconName::Archive))
                                    .label(if self.category == Cat::Modpack {
                                        "导入本地整合包"
                                    } else {
                                        "已安装资源"
                                    })
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if s.category == Cat::Modpack {
                                            let _ =
                                                s.owner.update(cx, |d, cx| d.import_pack(w, cx));
                                        } else {
                                            s.receipts(w, cx)
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(if self.category == Cat::Modpack {
                        "安装到独立的游戏实例。".into()
                    } else {
                        self.scope.as_ref().map_or_else(
                            || "安装时选择目标实例。".into(),
                            |s| {
                                format!(
                                    "正在为「{}」挑选 · {}",
                                    s.instance.name,
                                    super::subtitle(&s.instance)
                                )
                            },
                        )
                    }),
            );
        if let Some(e) = &self.note {
            page = page.child(e.clone());
        }
        if let Some(e) = &self.bookmark_error {
            page = page.child(div().text_color(cx.theme().danger).child(e.clone()))
        }
        page = page
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.text)
                                .aria_label(format!("搜索{label}"))
                                .prefix(Icon::from(IconName::Search)),
                        ),
                    )
                    .child(
                        Button::new("search-resources")
                            .outline()
                            .label("搜索")
                            .on_click(cx.listener(|s, _, _, cx| s.search(cx))),
                    )
                    .child("来源")
                    .child(
                        div().w(px(145.)).child(
                            Field::new(&self.source)
                                .accessibility_label("来源")
                                .menu_width(px(205.)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        if self.query.is_empty() {
                            format!("热门{label}")
                        } else {
                            "搜索结果".into()
                        },
                    ))
                    .children(
                        self.scope
                            .as_ref()
                            .filter(|_| self.category != Cat::Modpack)
                            .map(|r| {
                                Checkbox::new("scope-match")
                                    .label(format!("仅看适配「{}」的资源", r.instance.name))
                                    .checked(self.matching)
                                    .on_click(cx.listener(|s, v, _, cx| {
                                        s.matching = *v;
                                        s.search(cx)
                                    }))
                            }),
                    ),
            );
        for (ix, lane) in self.lanes.iter().enumerate() {
            if self.source_id != "all" && self.source_id != SOURCES[ix].id() {
                continue;
            }
            if let Some(e) = &lane.error {
                page = page.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().child(format!("{}：{e}", SOURCE_LABELS[ix])))
                        .child(
                            Button::new(("retry-source", ix))
                                .ghost()
                                .label("重试")
                                .on_click(cx.listener(move |s, _, _, cx| s.load_lane(ix, cx))),
                        ),
                );
                if ix == 1 {
                    page = page.child(
                        div().child(
                            Button::new("curseforge-settings")
                                .outline()
                                .label("CurseForge 设置")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let _ = s.owner.update(cx, |d, cx| {
                                        d.show_preferences(w, cx);
                                        if let Some(p) = &d.settings_page {
                                            p.update(cx, |s, cx| s.community_settings(cx))
                                        }
                                    });
                                })),
                        ),
                    )
                }
            }
            if lane.busy {
                page = page.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("正在读取 {}…", SOURCE_LABELS[ix])),
                )
            }
            if lane.items.is_empty() {
                page = page.children(lane.empty.clone());
            }
        }
        for &(ix, n) in &self.order {
            page = page.child(self.result_row(&self.lanes[ix].items[n], cx))
        }
        if self.order.is_empty() && !self.query.is_empty() && self.lanes.iter().all(|l| !l.busy) {
            page = page.child(
                div().child(
                    Button::new("clear-resource-search")
                        .outline()
                        .label("清除搜索")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.text.update(cx, |i, cx| i.set_value("", w, cx));
                            s.matching = false;
                            s.search(cx)
                        })),
                ),
            )
        }
        for (ix, lane) in self.lanes.iter().enumerate() {
            if lane.more && !lane.busy {
                page = page.child(
                    Button::new(("more-source", ix))
                        .outline()
                        .label(format!("更多 {}", SOURCE_LABELS[ix]))
                        .on_click(cx.listener(move |s, _, _, cx| s.load_lane(ix, cx))),
                )
            }
        }
        page
    }
}

impl Render for Resources {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = [
            ("all", "全部"),
            ("modrinth-v2", "Modrinth"),
            ("curseforge-v1", "CurseForge"),
        ]
        .map(|(id, l)| Choice::new(id, l, ""))
        .to_vec();
        picker::sync(&self.source, options, Some(&self.source_id), w, cx);
        self.window = w.window_handle();
        let body = if self.project.is_some() {
            self.detail_view(w, cx)
        } else {
            self.results(cx)
        };
        div()
            .id("community-scroll")
            .size_full()
            .min_h_0()
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .on_scroll(cx.listener(|s, _, w, cx| {
                if s.project.is_some() {
                    return;
                }
                let model = cx.weak_entity();
                w.on_next_frame(move |_, cx| {
                    let _ = model.update(cx, |s, cx| {
                        let max = s.scroll.max_offset().y;
                        if s.project.is_none()
                            && max > px(0.)
                            && s.scroll.offset().y.abs() + px(90.) >= max
                        {
                            for i in 0..2 {
                                if s.lanes[i].more && !s.lanes[i].busy && s.lanes[i].error.is_none()
                                {
                                    s.load_lane(i, cx)
                                }
                            }
                        }
                    });
                });
            }))
            .child(body)
    }
}
