use crate::{
    catalog_art as artwork,
    catalog_feed::{self, Feed, Viewport, ViewportProbe},
    catalog_selection::{self, Choice as SourceChoice, Scope as SourceScope},
};
mod confirmation;
mod detail;
mod filters;
mod project;
mod providers;
mod targets;
mod tools;
use crate::{
    Desktop, Page,
    picker::{self, Choice, Confirm, Field, Picker},
    player::Row,
    ui,
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{ops::Range, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::{
    AppService,
    catalog_provider::{CatalogProvider, CatalogQuery},
};
use ylmcl_contract::{
    AcquisitionCategory as Cat, PageRequest, ResourceFile, ResourceFilesResponse, ResourceProject,
    ResourceSource,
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
        let rule = t.border.opacity(0.65);
        let mut strip = div()
            .flex()
            .when(width < 750., |d| d.flex_col())
            .rounded(px(13.))
            .bg(t.secondary.opacity(0.74))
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
                            div()
                                .size(px(47.))
                                .rounded(px(11.))
                                .bg(t.background.opacity(0.8))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(img(self.resource_art[i].clone()).size(px(35.))),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(label),
                                )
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
    pub(crate) fn browse_mods_for_instance(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self
            .shelf
            .as_ref()
            .and_then(|s| s.rows.iter().find(|r| r.instance.id == id))
            .cloned()
        else {
            return;
        };
        self.center_scope = Some(row);
        self.browse_category(Cat::Mod, w, cx);
    }
    pub(crate) fn browse_category(&mut self, cat: Cat, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.center_scope.as_ref().map(|scope| {
            self.shelf
                .as_ref()
                .and_then(|s| s.rows.iter().find(|r| r.instance.id == scope.instance.id))
                .unwrap_or(scope)
                .clone()
        });
        let scope_id = scope.as_ref().map(|r| r.instance.id.as_str());
        let browsing = matches!(self.page, Page::Resources | Page::Catalog);
        let prior =
            self.resources.as_ref().map(|r| r.read(cx)).filter(|r| {
                browsing && r.scope.as_ref().map(|r| r.instance.id.as_str()) == scope_id
            });
        if self.page == Page::Resources && prior.is_some_and(|r| r.category == cat) {
            return;
        }
        let selected = prior
            .map(|r| r.filters.selected.clone())
            .unwrap_or_else(|| {
                scope
                    .as_ref()
                    .map(|r| filters::Selection::for_instance(&r.instance))
                    .unwrap_or_default()
            });
        if self.page == Page::Resources {
            self.remember_visit(cx);
            if let Some(resources) = &self.resources {
                resources.update(cx, |r, cx| r.park_catalogue(cx));
            }
        } else {
            self.before_page(Page::Resources, cx)
        }

        let origin = filters::Origin {
            scope,
            selected,
            context: filters::BrowseContext::from_shelf(self.shelf.as_ref()),
        };
        let owner = cx.weak_entity();
        self.resources = Some(cx.new(|cx| {
            Resources::new(
                cat,
                origin,
                self.service.clone(),
                self.runtime.clone(),
                owner,
                w,
                cx,
            )
        }));
        self.set_page(Page::Resources, cx);
        cx.notify()
    }
}
const RESULT_STRIDE: f32 = 95.;
struct ProjectFields {
    game: Picker,
    loader: Picker,
    _subs: [Subscription; 2],
}

struct CatalogueFields {
    text: Entity<InputState>,
    game: Picker,
    loader: Picker,
    _subs: [Subscription; 3],
}

struct InstallFields {
    destination: Picker,
    world: Picker,
    name: Entity<InputState>,
    game_java: Entity<InputState>,
    installer_java: Entity<InputState>,
    _subs: [Subscription; 3],
}

pub struct Resources {
    pub(crate) category: Cat,
    pub(crate) scope: Option<Row>,
    service: Arc<AppService>,
    rt: Handle,
    owner: WeakEntity<Desktop>,
    view_id: EntityId,
    catalogue_fields: Option<CatalogueFields>,
    catalogue_edited: bool,
    catalogue_visible: bool,
    source_choice: SourceChoice,
    filters: filters::Filters,
    query: String,
    feed: Feed,
    bookmarks: Vec<ResourceProject>,
    saved_only: bool,
    bookmark_busy: bool,
    bookmark_error: Option<String>,
    note: Option<String>,
    _subs: Vec<Subscription>,
    project: Option<ResourceProject>,
    project_fields: Option<ProjectFields>,
    install_fields: Option<InstallFields>,
    provider_detail: Option<providers::Detail>,
    loader_id: String,
    world_id: Option<String>,
    worlds: Result<Vec<ylmcl_app::DataPackWorld>, String>,
    world_loading: bool,
    world_epoch: u64,
    window: AnyWindowHandle,
    art: Entity<artwork::Gallery>,
    fallback: Arc<Image>,
    /// The first item is the catalogue controls and the last item the paging
    /// footer. Preserve this scroll state while drilling into a project.
    results_list: ListState,
    probe: ViewportProbe,
    list_focus: FocusHandle,
    warm: Range<usize>,
    visible_rows: Range<usize>,
    detail_scroll: ScrollHandle,
    return_row: Option<(String, FocusHandle)>,
    back: FocusHandle,

    game_id: Option<String>,
    files: Option<ResourceFilesResponse>,
    files_error: Option<String>,
    file_busy: bool,
    file_epoch: u64,
    file_request: Option<tokio::task::AbortHandle>,
    chosen: Option<ResourceFile>,
    delivery: Option<detail::Delivery>,
    target_id: Option<String>,
    targets_dirty: bool,
    installing: bool,
}
fn caption(c: Cat) -> &'static str {
    crate::download_center::label(c)
}
impl Resources {
    fn new(
        category: Cat,
        mut origin: filters::Origin,
        service: Arc<AppService>,
        rt: Handle,
        owner: WeakEntity<Desktop>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filters = filters::Filters::new(&mut origin);
        let filters::Origin { scope, .. } = origin;
        let providers = CatalogProvider::for_category(category, false);
        let source_choice = catalog_selection::preference(SourceScope::Player(category), cx);
        let art = artwork::for_viewport(rt.clone(), cx);
        let visit = cx.entity_id();
        let fallback = items()[match category {
            Cat::Mod => 1,
            Cat::Modpack => 0,
            Cat::ResourcePack => 2,
            Cat::ShaderPack => 3,
            Cat::DataPack => 4,
            _ => unreachable!(),
        }]
        .clone();
        let subs = vec![cx.observe(&art, |s, gallery, cx| {
            if s.visible(cx) {
                let gallery = gallery.read(cx);
                let impacted = if s.saved_only {
                    s.bookmarks
                        .iter()
                        .filter_map(|p| p.icon_url.as_deref())
                        .any(|key| gallery.changed(key))
                } else {
                    s.warm
                        .clone()
                        .filter_map(|i| s.feed.row(i))
                        .filter_map(|(_, p)| p.icon_url.as_deref())
                        .any(|key| gallery.changed(key))
                };
                if impacted {
                    cx.notify();
                }
            }
        })];

        let mut s = Self {
            category,
            scope,
            service,
            rt,
            owner,
            view_id: visit,
            catalogue_fields: None,
            catalogue_edited: false,
            catalogue_visible: true,
            source_choice,
            filters,
            query: String::new(),
            feed: Feed::new(providers),
            bookmarks: vec![],
            saved_only: false,
            bookmark_busy: false,
            bookmark_error: None,
            note: None,
            _subs: subs,
            project: None,
            project_fields: None,
            install_fields: None,
            provider_detail: None,
            loader_id: String::new(),
            world_id: None,
            worlds: Ok(vec![]),
            world_loading: false,
            world_epoch: 0,
            window: w.window_handle(),
            art,
            fallback,
            results_list: ListState::new(2, ListAlignment::Top, px(180.)),
            probe: ViewportProbe::default(),
            list_focus: cx.focus_handle(),
            warm: 0..7,
            visible_rows: 0..7,
            detail_scroll: ScrollHandle::new(),
            return_row: None,
            back: cx.focus_handle(),

            game_id: None,
            files: None,
            files_error: None,
            file_busy: false,
            file_epoch: 0,
            file_request: None,
            chosen: None,
            delivery: None,
            target_id: None,
            targets_dirty: false,
            installing: false,
        };
        s.mount_catalogue(w, cx);
        s.bookmark(None, cx);
        s.read_filter_versions(cx);
        s.search(cx);
        s
    }

    /// Readback, row order and the exact scroll anchor belong to the visit.
    /// An untouched catalogue needs none of its picker/input entities while
    /// parked. Edited controls are retained with their existing undo state.
    pub(crate) fn park_catalogue(&mut self, cx: &mut Context<Self>) {
        self.park_result_delivery(cx);
        if !self.catalogue_edited && self.project.is_none() {
            self.catalogue_fields = None;
            self.filters.dirty = true;
        }
    }

    fn mount_catalogue(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.catalogue_fields.get_or_insert_with(|| {
            let text = cx.new(|cx| InputState::new(w, cx).placeholder("搜索中文或英文名称"));
            let game = picker::new(w, cx);
            let loader = picker::new(w, cx);
            let subs = [
                cx.subscribe(&text, |s, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => s.catalogue_edited = true,
                    InputEvent::PressEnter { .. } => s.search(cx),
                    _ => {}
                }),
                cx.subscribe(&game, |s, _, Confirm(id): &Confirm, cx| {
                    s.catalogue_edited = true;
                    s.change_filter_value(id.clone(), true, cx);
                }),
                cx.subscribe(&loader, |s, _, Confirm(id): &Confirm, cx| {
                    s.catalogue_edited = true;
                    s.change_filter_value(id.clone(), false, cx);
                }),
            ];
            CatalogueFields {
                text,
                game,
                loader,
                _subs: subs,
            }
        });
    }

    fn catalogue_fields(&self) -> &CatalogueFields {
        self.catalogue_fields.as_ref().expect("mounted catalogue")
    }

    fn mount_project_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.project_fields.get_or_insert_with(|| {
            let game = picker::new(w, cx);
            let loader = picker::new(w, cx);
            let subs = [
                cx.subscribe(&game, |s, _, Confirm(id): &Confirm, cx| {
                    s.game_id = Some(id.clone());
                    s.read_files(0, cx);
                }),
                cx.subscribe(&loader, |s, _, Confirm(id): &Confirm, cx| {
                    s.loader_id = id.clone();
                    s.read_files(0, cx);
                }),
            ];
            ProjectFields {
                game,
                loader,
                _subs: subs,
            }
        });
    }

    fn mount_install_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.install_fields.get_or_insert_with(|| {
            let destination = picker::new(w, cx);
            let world = picker::new(w, cx);
            let name = cx.new(|cx| InputState::new(w, cx).placeholder("新实例名称"));
            let game_java = cx.new(|cx| InputState::new(w, cx).placeholder("自动选择游戏 Java"));
            let installer_java =
                cx.new(|cx| InputState::new(w, cx).placeholder("按安装要求选择 Java"));
            let subs = [
                cx.subscribe(&destination, |s, _, Confirm(id): &Confirm, cx| {
                    if s.installing {
                        return;
                    }
                    s.target_id = Some(id.clone());
                    s.read_worlds(cx);
                    cx.notify();
                }),
                cx.subscribe(&world, |s, _, Confirm(id): &Confirm, cx| {
                    if s.installing {
                        return;
                    }
                    if !s.worlds.as_ref().is_ok_and(|all| all.iter().any(|w| w.folder() == id)) {
                        return;
                    }
                    s.files_error = None;
                    s.world_id = Some(id.clone());
                    cx.notify();
                }),
                cx.subscribe(&name, |_, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ];
            InstallFields {
                destination,
                world,
                name,
                game_java,
                installer_java,
                _subs: subs,
            }
        });
    }

    fn project_fields(&self) -> &ProjectFields {
        self.project_fields
            .as_ref()
            .expect("opened resource project")
    }

    fn install_fields(&self) -> &InstallFields {
        self.install_fields
            .as_ref()
            .expect("inspected resource file")
    }
    pub(crate) fn reload_source_preference(&mut self, cx: &mut Context<Self>) {
        let choice = catalog_selection::preference(SourceScope::Player(self.category), cx);
        if self.source_choice != choice {
            self.source_choice = choice;
            self.search(cx);
        }
    }
    fn choose_sources(&mut self, choice: SourceChoice, cx: &mut Context<Self>) {
        if self.source_choice != choice {
            self.source_choice = choice;
            catalog_selection::save(SourceScope::Player(self.category), choice, cx);
            self.search(cx);
        }
    }

    // The host parks the current Resources entity when changing pages.
    // Let its click handler finish before asking the host to update it.
    fn navigate(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
        go: impl FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) {
        let owner = self.owner.clone();
        let from = self.view_id;
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |d, cx| {
                if d.page == Page::Resources
                    && d.resources
                        .as_ref()
                        .is_some_and(|view| view.entity_id() == from)
                {
                    go(d, w, cx);
                }
            });
        });
    }

    fn visible(&self, cx: &App) -> bool {
        self.catalogue_visible
            && self
                .owner
                .read_with(cx, |owner, _| {
                    owner.page == Page::Resources
                        && owner
                            .resources
                            .as_ref()
                            .is_some_and(|view| view.entity_id() == self.view_id)
                })
                .unwrap_or(false)
    }

    fn park_result_delivery(&mut self, cx: &mut Context<Self>) {
        // Keep admitted pages and the anchor with this historical visit;
        // only stop speculation and unpin its viewport's thumbnails.
        self.feed.park_viewport();
        self.probe.invalidate();
        self.catalogue_visible = false;
        self.warm = 0..0;
        self.visible_rows = 0..0;
        self.clear_result_art(cx);
    }

    fn clear_result_art(&self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        self.art.update(cx, |a, _| a.remove_viewport(id));
    }

    fn apply_viewport(&mut self, generation: u64, viewport: Viewport, cx: &mut Context<Self>) {
        if self.project.is_some() || !self.visible(cx) || !self.feed.observe(generation, viewport) {
            return;
        }
        let warm = viewport.first.saturating_sub(1)..(viewport.end + 3).min(self.feed.len());
        let visible = viewport.first..viewport.end;
        if warm != self.warm || visible != self.visible_rows {
            self.warm = warm;
            self.visible_rows = visible;
            self.warm_result_art(cx);
        }
        self.prefetch(cx);
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn replay_status(&self, window: &Window) -> serde_json::Value {
        serde_json::json!({
            "samples":self.feed.replay_samples(),
            "search_chars":self.query.chars().count(),
            "anchor":[self.results_list.logical_scroll_top().item_ix,
                f32::from(self.results_list.logical_scroll_top().offset_in_item)],
            "restored_focus":self.return_row.as_ref().is_some_and(|(_, f)| f.is_focused(window)),
            "sources": self.feed.providers().iter().enumerate().filter_map(|(i, p)| self.feed.selected(i).then_some(p.id())).collect::<Vec<_>>(),
            "cancelled": self.feed.cancelled(),
            "results": (0..self.feed.len().min(36)).filter_map(|i| self.feed.row(i)).map(|(_, p)| (&p.source_id, &p.project_id)).collect::<Vec<_>>(),
            "lifecycle": {
                "visible_rows": self.visible_rows.len(),
                "browse_controls": self.catalogue_fields.is_some(),
                "browse_edited": self.catalogue_edited,
                "project_controls": self.project_fields.is_some(),
                "install_controls": self.install_fields.is_some(),
                "generation": self.feed.generation(),
                "pages_started": self.feed.replay_pages_started(),
            },
        })
    }

    fn prefetch(&mut self, cx: &mut Context<Self>) {
        catalog_feed::defer_rank(&mut self.feed, Self::flush_rank, cx);
        for i in 0..self.feed.providers().len() {
            if let Some(offset) = self.feed.demand(i) {
                self.load_lane(i, offset, cx);
            }
        }
    }

    fn warm_result_art(&self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        let requested = self
            .visible_rows
            .clone()
            .chain(self.warm.clone().filter(|i| !self.visible_rows.contains(i)))
            .filter_map(|i| {
                let (_, row) = self.feed.row(i)?;
                Some((row.icon_url.as_deref()?, self.visible_rows.contains(&i)))
            });
        self.art
            .update(cx, |a, cx| a.set_viewport(id, requested, cx));
    }

    fn remeasure_results_header(&self) {
        self.results_list.remeasure_items(0..1);
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        if let Some(fields) = &self.catalogue_fields {
            self.query = fields.text.read(cx).value().trim().to_string();
        }
        self.feed.reset(
            self.source_choice.effective(self.feed.providers()),
            !self.query.is_empty(),
        );
        self.clear_result_art(cx);
        self.results_list.reset(2);
        self.return_row = None;
        self.warm = 0..7;
        self.visible_rows = 0..7;
        if self.catalogue_visible {
            self.prefetch(cx);
        }
        cx.notify()
    }

    fn update_ranked_rows(&mut self, old: usize, cx: &mut Context<Self>) {
        let added = self.feed.len() - old;
        if added != 0 {
            self.results_list.splice(old + 1..old + 1, added);
            if self.project.is_none() && self.visible(cx) {
                self.warm_result_art(cx);
            }
        }
    }

    fn flush_rank(&mut self, generation: u64, cx: &mut Context<Self>) {
        let old = self.feed.len();
        if self.feed.flush_rank(generation) {
            self.update_ranked_rows(old, cx);
            if self.feed.len() == old && self.project.is_none() && self.visible(cx) {
                self.prefetch(cx);
            }
            self.remeasure_results_header();
            cx.notify();
        }
    }

    fn cancel_search(&mut self, cx: &mut Context<Self>) {
        let old = self.feed.len();
        self.feed.cancel();
        self.update_ranked_rows(old, cx);
        self.remeasure_results_header();
        cx.notify();
    }

    fn load_lane(&mut self, ix: usize, offset: u32, cx: &mut Context<Self>) {
        let base = if self.feed.selected_count() > 1 {
            10
        } else {
            20
        };
        let Some(page) = self.feed.page_request(ix, offset, base, RESULT_STRIDE) else {
            return;
        };
        let provider = self.feed.providers()[ix];
        let query = CatalogQuery {
            plugins: false,
            category: self.category,
            search: self.query.clone(),
            game_version: self.filters.selected.game().map(str::to_owned),
            loader: self
                .filters
                .selected
                .loader(self.category)
                .map(str::to_owned),
            page,
        };
        let service = self.service.clone();
        let task = self
            .rt
            .spawn(async move { service.search_catalog_provider(provider, query).await });
        let ticket = self.feed.start(ix, page, task.abort_handle());
        if offset == 0 {
            self.remeasure_results_header();
        }
        cx.spawn(async move |v, cx| {
            let result = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                let old = s.feed.len();
                if !s.feed.receive(ticket, result) {
                    return;
                }
                s.update_ranked_rows(old, cx);
                catalog_feed::defer_rank(&mut s.feed, Self::flush_rank, cx);
                if s.feed.len() == old && s.project.is_none() && s.visible(cx) {
                    // No geometry change: the probe will not fire for a duplicate/empty page.
                    s.prefetch(cx);
                }
                if offset == 0 {
                    s.remeasure_results_header();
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
    fn result_row(&self, p: &Arc<ResourceProject>, cx: &Context<Self>) -> Div {
        let title = p.localized_title.as_ref().unwrap_or(&p.title).clone();
        let key = format!("{}:{}", p.source_id, p.project_id);
        let sub_title = p
            .localized_title
            .as_ref()
            .filter(|name| *name != &p.title)
            .map(|_| p.title.clone());
        let tags = crate::catalog::facts::tags(&p.categories);
        let range = detail::game_range(&p.game_versions);
        let provider = CatalogProvider::find(&p.source_id);
        let legacy = provider.and_then(CatalogProvider::legacy).is_some();
        let edition_count = self.feed.editions(p).len();
        let item = p.clone();
        let save = p.clone();
        let saved = self
            .bookmarks
            .iter()
            .any(|x| x.source_id == p.source_id && x.project_id == p.project_id);
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .h(px(RESULT_STRIDE))
            .rounded(px(11.))
            .pr_2()
            .border_t_1()
            .border_color(cx.theme().border.opacity(0.56))
            .hover(|d| d.bg(ui::row_hover(cx.theme().secondary, cx)))
            .child(ui::row_body(
                Button::new(SharedString::from(key.clone()))
                    .accessibility_label(format!("查看项目：{title}"))
                    .min_w_0()
                    .flex_1()
                    .h(px(RESULT_STRIDE - 1.))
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
                                .size(px(54.))
                                .flex_shrink_0()
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(10.)),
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
                                            .text_size(px(16.))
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
                                            .children(
                                                p.updated_at
                                                    .as_deref()
                                                    .and_then(|v| v.get(..10))
                                                    .map(|v| format!("更新于 {v}")),
                                            )
                                            .child(
                                                provider.map_or("未知来源", CatalogProvider::label),
                                            )
                                            .when(edition_count > 1, |d| {
                                                d.child(format!("{edition_count} 个发行源"))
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
                        if legacy {
                            s.open_project(item.as_ref().clone(), w, cx)
                        } else if let Some(provider) = provider {
                            s.open_provider_project(provider, item.as_ref().clone(), w, cx)
                        }
                    })),
            ))
            .children(legacy.then(|| {
                Button::new(SharedString::from(format!("save-{key}")))
                    .ghost()
                    .accessibility_label(format!(
                        "{}：{}",
                        if saved { "取消收藏" } else { "想试试" },
                        save.localized_title.as_ref().unwrap_or(&save.title)
                    ))
                    .toggled(saved)
                    .icon(Icon::from(IconName::Heart).size(px(16.)))
                    .when(saved, |b| b.text_color(cx.theme().primary))
                    .tooltip(if saved {
                        "从想试试里移除"
                    } else {
                        "保存到想试试，稍后可在当前分类找到它"
                    })
                    .disabled(self.bookmark_busy)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.bookmark(Some((save.as_ref().clone(), !saved)), cx)
                    }))
            }))
    }
}
impl Resources {
    fn results_header(&self, cx: &Context<Self>) -> Div {
        let label = caption(self.category);
        let muted = cx.theme().muted_foreground;
        let mut page = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        ui::row().gap_3().child(ui::heading(label)).child(
                            ui::explain("resource-sources-guide","筛选与安装目标",
                                "按版本、加载器或来源缩小范围，打开项目后再选发行版。",
                                "筛选不会改动游戏。确认安装时再核对目标游戏。来源标注可能不完整，适配版本也不能保证所有模组能一起运行。",cx))
                        .when(self.category!=Cat::Modpack,|d|d.children(self.scope.as_ref().map(|s|
                            ui::note(format!("来自 {} · {}",s.display_name(), super::subtitle(&s.instance)),cx).max_w(px(349.)).truncate()))),
                    )
                    .child({
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                Button::new("saved-resources")
                                    .ghost().icon(ui::icon(IconName::Heart))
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
                            )
                    }),
            )
            ;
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
                            Input::new(&self.catalogue_fields().text)
                                .aria_label(format!("搜索{label}"))
                                .prefix(Icon::from(IconName::Search)),
                        ),
                    )
                    .child(
                        Button::new("search-resources")
                            .primary()
                            .h(px(36.))
                            .min_w(px(82.))
                            .label("搜索")
                            .on_click(cx.listener(|s, _, _, cx| s.search(cx))),
                    ),
            )
            .child(self.filter_ui(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        if self.query.is_empty()
                            && self.filters.selected.game().is_none()
                            && self.filters.selected.loader(self.category).is_none()
                        {
                            format!("热门{label}")
                        } else {
                            "搜索结果".into()
                        },
                    ))
                    .children(self.filters.selected.game().map(|v| {
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(format!("Minecraft {v}"))
                    }))
                    .child(div().flex_1())
                    .children(catalog_feed::search_status(
                        &self.feed,
                        Self::cancel_search,
                        cx,
                    )),
            );
        for (ix, lane) in self.feed.lanes.iter().enumerate() {
            if !self.feed.selected(ix) {
                continue;
            }
            if let Some((0, issue)) = &lane.issue {
                let provider = self.feed.providers()[ix];
                let title = if provider == CatalogProvider::CurseForge
                    && (issue.contains("API key") || issue.contains("CurseForge 凭据"))
                {
                    "CurseForge 暂未连接，检查访问设置后可以重试。".to_string()
                } else {
                    format!("{} · {issue}", provider.label())
                };
                let mut partial = ui::row()
                    .w_full()
                    .gap_2()
                    .child(ui::icon(IconName::Info).text_color(muted))
                    .child(ui::note(title, cx).min_w_0().flex_1().truncate());
                if provider == CatalogProvider::CurseForge {
                    partial = partial.child(
                        Button::new("curseforge-settings")
                            .ghost()
                            .label("访问设置")
                            .accessibility_label("CurseForge 设置")
                            .tooltip(format!("{issue}\n打开 CurseForge 访问设置。"))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.navigate(w, cx, |d, w, cx| {
                                    d.show_preferences(w, cx);
                                    if let Some(p) = &d.settings_page {
                                        p.update(cx, |s, cx| s.community_settings(cx))
                                    }
                                });
                            })),
                    );
                } else if provider.legacy().is_none() {
                    partial = partial.child(
                        Button::new(("catalog-site-fallback", ix))
                            .ghost()
                            .label(format!("打开 {} 官网", provider.label()))
                            .on_click(move |_, _, cx| cx.open_url(provider.website())),
                    );
                }
                page = page.child(
                    partial.child(
                        Button::new(("retry-source", ix))
                            .ghost()
                            .label("重试")
                            .tooltip(format!(
                                "{}\n仅重新查找 {} 的结果。",
                                issue,
                                provider.label()
                            ))
                            .on_click(cx.listener(move |s, _, _, cx| s.load_lane(ix, 0, cx))),
                    ),
                );
            }
            if lane.page.is_none() && lane.pending() {
                page = page.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("正在读取 {}…", self.feed.providers()[ix].label())),
                )
            }
            if lane.page.is_none_or(|p| !p.has_more) && lane.is_empty() {
                page = page.children(lane.empty.clone());
            }
        }
        page
    }

    fn results_footer(&self, cx: &Context<Self>) -> Div {
        let mut tail = div()
            .w_full()
            .h(px(44.))
            .flex()
            .items_center()
            .gap_2()
            .overflow_hidden();
        if self.feed.limited {
            return tail.child("本次浏览已达到容量上限，请缩小搜索范围。");
        }
        if self.feed.len() == 0
            && !self.query.is_empty()
            && self.feed.lanes.iter().all(|l| !l.pending())
        {
            tail = tail.child(
                Button::new("clear-resource-search")
                    .outline()
                    .label("清除搜索")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.catalogue_fields()
                            .text
                            .update(cx, |i, cx| i.set_value("", w, cx));
                        s.search(cx)
                    })),
            );
        }
        for (ix, lane) in self.feed.lanes.iter().enumerate() {
            if lane.limited {
                tail = tail.child(div().text_sm().child(format!(
                    "{} 已到来源浏览上限",
                    self.feed.providers()[ix].label()
                )));
            } else if let Some((offset, message)) = lane.issue.as_ref().filter(|(o, _)| *o > 0) {
                let offset = *offset;
                tail = tail.child(
                    Button::new(("retry-more", ix))
                        .outline()
                        .label(format!("重试 {}", self.feed.providers()[ix].label()))
                        .accessibility_label(format!(
                            "{}：{message}。重试",
                            self.feed.providers()[ix].label()
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| s.load_lane(ix, offset, cx))),
                );
            } else if lane.pending() && lane.page.is_some() {
                tail = tail.child(
                    div()
                        .text_sm()
                        .child(format!("正在读取 {}…", self.feed.providers()[ix].label())),
                );
            }
        }
        tail
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        if let Some(task) = self.file_request.take() {
            task.abort()
        }
    }
}
impl Render for Resources {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window = w.window_handle();
        if self.project.is_some() {
            return div()
                .id("project-scroll")
                .size_full()
                .min_h_0()
                .track_scroll(&self.detail_scroll)
                .overflow_y_scroll()
                .child(if self.provider_detail.is_some() {
                    self.provider_detail_view(cx)
                } else {
                    self.detail_view(w, cx)
                })
                .into_any_element();
        }
        self.catalogue_visible = true;
        self.mount_catalogue(w, cx);
        let fields = self.catalogue_fields.as_ref().expect("mounted catalogue");
        self.filters.sync(&fields.game, &fields.loader, w, cx);
        let render_item = cx.processor(|s, item: usize, _, cx| {
            if item == 0 {
                return s.results_header(cx).pb(px(10.)).into_any_element();
            }
            if let Some((_, row)) = s.feed.row(item - 1) {
                return s.result_row(row, cx).into_any_element();
            }
            s.results_footer(cx).into_any_element()
        });
        let keys = self.results_list.clone();
        let list_owner = cx.entity_id();
        let key_focus = self.list_focus.clone();
        div()
            .id("player-resource-list")
            .track_focus(&self.list_focus)
            .tab_stop(true)
            .aria_label("资源搜索结果")
            .relative()
            .size_full()
            .min_h_0()
            .capture_key_down(move |e, w, cx| {
                crate::catalog_feed::page_keys(list_owner, &key_focus, &keys, e, w, cx)
            })
            .child(
                list(self.results_list.clone(), render_item)
                    .size_full()
                    .pr(px(10.)),
            )
            .vertical_scrollbar(&self.results_list)
            .child(self.probe.overlay(
                cx,
                &self.results_list,
                &self.feed,
                1,
                RESULT_STRIDE,
                Self::apply_viewport,
            ))
            .into_any_element()
    }
}
