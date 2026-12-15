use super::*;
use crate::{
    catalog_feed,
    catalog_selection::{self, Choice as SourceChoice, Scope as SourceScope},
};
use create::{Mode, version_field};
use feed::{Feed, Viewport, ViewportProbe, source_name};
use ylmcl_app::catalog_provider::{CatalogQuery, SERVER_PACK_PROVIDERS as SOURCES};

const PACK_STRIDE: f32 = 80.;
use ylmcl_contract::{
    AcquisitionAvailability as Availability, AcquisitionCategory, PageInfo, PageRequest,
    ResourceFile, ResourceFilesRequest, ResourceProject, ResourceSource, ServerPackChoice,
};

pub(super) fn title(project: &ResourceProject) -> &str {
    project.localized_title.as_deref().unwrap_or(&project.title)
}

pub(super) fn file_name(file: &ResourceFile) -> &str {
    file.version_name.as_deref().unwrap_or(&file.file_name)
}

pub(super) fn release_detail(file: &ResourceFile) -> String {
    let tag = match file.release_channel.as_deref() {
        Some("release") => "正式版",
        Some("beta") => "测试版",
        Some("alpha") => "早期版",
        Some(s) => s,
        None => "",
    };
    let date = file.published_at.as_deref().unwrap_or("");
    let mut details = [tag, date.get(..10).unwrap_or(date)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if !file.loaders.is_empty() {
        details.push(file.loaders.join(" / "));
    }
    details.join(" · ")
}

struct Detail {
    source: ResourceSource,
    project: ResourceProject,
    version: Option<String>,
    files: Vec<ResourceFile>,
    files_page: Option<PageInfo>,
    issue: Option<(u32, String)>,
    chosen: Option<ResourceFile>,
}

pub(super) struct Packs {
    search: Entity<InputState>,
    filter_picker: Picker,
    target_picker: Picker,
    source_choice: SourceChoice,
    filter: Option<String>,
    term: String,
    pub(super) feed: Feed,
    list: ListState,
    probe: ViewportProbe,
    detail: Option<Detail>,
    return_row: Option<(String, FocusHandle)>,
    manifest_issue: Option<String>,
}

impl Packs {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Intake>) -> (Self, Vec<Subscription>) {
        let source_choice = catalog_selection::preference(SourceScope::ServerPack, cx);
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("例如 ATM10、Better MC"));
        let filter_picker = picker::new(w, cx);
        let target_picker = picker::new(w, cx);
        let filter = cx.subscribe(&filter_picker, |s: &mut Intake, _, event: &Confirm, cx| {
            s.packs.filter = (!event.0.is_empty()).then(|| event.0.clone());
            s.start_pack_search(cx);
        });
        let target = cx.subscribe(&target_picker, |s: &mut Intake, _, event: &Confirm, cx| {
            let Some(detail) = &mut s.packs.detail else {
                return;
            };
            detail.version = Some(event.0.clone());
            detail.chosen = None;
            s.reset_terms();
            s.load_pack_files(0, cx);
        });
        let enter = cx.subscribe(&search, |s: &mut Intake, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.start_pack_search(cx);
            }
        });
        (
            Self {
                search,
                filter_picker,
                target_picker,
                source_choice,
                filter: None,
                term: String::new(),
                feed: {
                    let mut feed = Feed::new(SOURCES);
                    feed.reset(source_choice.effective(SOURCES), false);
                    feed
                },
                list: ListState::new(2, ListAlignment::Top, px(180.)),
                probe: ViewportProbe::default(),
                detail: None,
                return_row: None,
                manifest_issue: None,
            },
            vec![filter, target, enter],
        )
    }

    pub(super) fn suspend(&mut self, cx: &mut App) {
        self.feed.suspend();
        for p in [&self.filter_picker, &self.target_picker] {
            p.update(cx, |p, cx| p.close(cx));
        }
    }
}

impl Intake {
    pub(super) fn enter_packs(&mut self, cx: &mut Context<Self>) {
        if self.packs.detail.is_none() {
            self.prefetch_packs(cx);
        }
        if self.games.is_none() {
            self.load_pack_manifest(cx);
        } else {
            let window = self.window;
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |s, cx| s.sync_pack_versions(w, cx));
                });
            });
        }
    }

    fn load_pack_manifest(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        self.packs.manifest_issue = None;
        self.load(
            async move { official_versions(&service).await },
            |s, result, w, cx| {
                match result {
                    Ok(games) => {
                        s.games = Some(games);
                        s.sync_pack_versions(w, cx);
                    }
                    Err(e) => s.packs.manifest_issue = Some(e),
                }
                cx.notify();
            },
            cx,
        );
    }

    fn sync_pack_versions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Some(Page::Create) || self.create.mode != Mode::Packs {
            return;
        }
        let official = self.games.as_deref().unwrap_or_default();
        if let Some(d) = &mut self.packs.detail {
            let supported = |v: &GameVersionEntry| d.project.game_versions.contains(&v.id);
            let mut rows = version_choices(official.iter().filter(|v| supported(v)));
            if rows.is_empty() {
                rows = version_choices(official.iter().filter(|v| v.channel == Channel::Release));
            }
            if d.version
                .as_ref()
                .is_none_or(|id| !rows.iter().any(|v| v.value == *id))
            {
                d.version = self
                    .packs
                    .filter
                    .as_ref()
                    .filter(|id| rows.iter().any(|v| &v.value == *id))
                    .cloned()
                    .or_else(|| rows.first().map(|r| r.value.clone()));
            }
            picker::sync(&self.packs.target_picker, rows, d.version.as_ref(), w, cx);
            if d.version.is_some()
                && d.files_page.is_none()
                && d.issue.is_none()
                && d.chosen.is_none()
            {
                self.load_pack_files(0, cx);
            }
        } else {
            let mut rows = vec![Choice::new("", "全部版本", "")];
            rows.extend(version_choices(official.iter().filter(|v| {
                matches!(v.channel, Channel::Release | Channel::Snapshot)
            })));
            let key = self.packs.filter.clone().unwrap_or_default();
            picker::sync(&self.packs.filter_picker, rows, Some(&key), w, cx);
        }
        cx.notify();
    }

    fn start_pack_search(&mut self, cx: &mut Context<Self>) {
        if self.page != Some(Page::Create)
            || self.create.mode != Mode::Packs
            || self.packs.detail.is_some()
        {
            return;
        }
        self.clear_extension_art(cx);
        self.packs.term = self.packs.search.read(cx).value().trim().to_owned();
        self.packs.return_row = None;
        self.packs.feed.reset(
            self.packs.source_choice.effective(SOURCES),
            !self.packs.term.is_empty(),
        );
        self.packs.list.reset(2);
        self.prefetch_packs(cx);
        cx.notify();
    }

    fn choose_pack_sources(&mut self, choice: SourceChoice, cx: &mut Context<Self>) {
        self.packs.source_choice = choice;
        catalog_selection::save(SourceScope::ServerPack, choice, cx);
        self.start_pack_search(cx);
    }

    fn apply_pack_rows(&mut self, old: usize) {
        let added = self.packs.feed.len() - old;
        if added != 0 {
            let tail = old + 1;
            self.packs.list.splice(tail..tail, added);
        }
    }

    fn flush_packs(&mut self, generation: u64, cx: &mut Context<Self>) {
        let old = self.packs.feed.len();
        if self.packs.feed.flush_rank(generation) {
            self.apply_pack_rows(old);
            if self.packs.feed.len() == old {
                self.prefetch_packs(cx);
            }
            cx.notify();
        }
    }

    fn cancel_pack_search(&mut self, cx: &mut Context<Self>) {
        let old = self.packs.feed.len();
        self.packs.feed.cancel();
        self.apply_pack_rows(old);
        cx.notify();
    }

    fn load_pack_lane(&mut self, i: usize, offset: u32, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let base = if self.packs.feed.selected_count() > 1 {
            10
        } else {
            20
        };
        let Some(page) = self.packs.feed.page_request(i, offset, base, PACK_STRIDE) else {
            return;
        };
        let query = CatalogQuery {
            plugins: false,
            category: AcquisitionCategory::Modpack,
            search: self.packs.term.clone(),
            game_version: self.packs.filter.clone(),
            loader: None,
            page,
        };
        self.packs.feed.begin(
            i,
            page,
            async move {
                service
                    .search_server_catalog_provider(SOURCES[i], query)
                    .await
                    .map_err(|e| e.message)
            },
            &self.runtime,
            |s, cx, ticket, result| {
                let old = s.packs.feed.len();
                if s.packs.feed.receive(ticket, result) {
                    s.apply_pack_rows(old);
                    catalog_feed::defer_rank(&mut s.packs.feed, Self::flush_packs, cx);
                    if s.packs.feed.len() == old {
                        s.prefetch_packs(cx);
                    }
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub(super) fn browsing_packs(&self) -> bool {
        self.page == Some(Page::Create)
            && self.create.mode == Mode::Packs
            && self.packs.detail.is_none()
    }

    fn apply_pack_viewport(&mut self, generation: u64, viewport: Viewport, cx: &mut Context<Self>) {
        if self.browsing_packs() && self.packs.feed.observe(generation, viewport) {
            self.update_visible_badges(viewport, cx);
            self.prefetch_packs(cx);
        }
    }

    fn prefetch_packs(&mut self, cx: &mut Context<Self>) {
        if !self.browsing_packs() {
            return;
        }
        catalog_feed::defer_rank(&mut self.packs.feed, Self::flush_packs, cx);
        for i in 0..SOURCES.len() {
            if let Some(offset) = self.packs.feed.demand(i) {
                self.load_pack_lane(i, offset, cx);
            }
        }
    }

    fn open_pack(
        &mut self,
        source: ResourceSource,
        project: ResourceProject,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if project.source_id != source.id() {
            return;
        }
        self.packs.return_row = Some((
            format!("{}:{}", source.id(), project.project_id),
            cx.focus_handle(),
        ));
        self.packs.suspend(cx);
        self.clear_extension_art(cx);
        self.reset_terms();
        self.packs.detail = Some(Detail {
            source,
            project,
            version: self.packs.filter.clone(),
            files: Vec::new(),
            files_page: None,
            issue: None,
            chosen: None,
        });
        self.catalog_back.focus(w, cx);
        if self.games.is_some() {
            self.sync_pack_versions(w, cx);
        } else {
            self.load_pack_manifest(cx);
        }
        cx.notify();
    }

    fn load_pack_files(&mut self, offset: u32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.packs.detail else {
            return;
        };
        let Some(version) = d.version.clone() else {
            return;
        };
        d.issue = None;
        if offset == 0 {
            d.files.clear();
            d.files_page = None;
        }
        let service = self.service.clone();
        let request = ResourceFilesRequest {
            source: d.source,
            project_id: d.project.project_id.clone(),
            game_version: version,
            loader: None,
            page: PageRequest { offset, limit: 18 },
        };
        self.load(
            async move {
                service
                    .server_pack_files(request)
                    .await
                    .map_err(|e| e.message)
            },
            move |s, result, _, cx| {
                if let Some(d) = &mut s.packs.detail {
                    match result {
                        Ok(list) => {
                            for file in list.files {
                                if !d.files.iter().any(|old| old.file_id == file.file_id) {
                                    d.files.push(file);
                                }
                            }
                            d.files_page = Some(list.page);
                        }
                        Err(e) => d.issue = Some((offset, e)),
                    }
                }
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn pack_recipe(&self) -> Option<Value> {
        let d = self.packs.detail.as_ref()?;
        let file = d.chosen.as_ref()?;
        Some(json!({
            "title":d.project.title,
            "pack":ServerPackChoice {
                source:d.source,
                project_id:d.project.project_id.clone(),
                file_id:file.file_id.clone(),
                game_version:d.version.clone()?,
            }
        }))
    }

    pub(super) fn packs_view(&self, cx: &mut Context<Self>) -> Div {
        if let Some(detail) = &self.packs.detail {
            return self.detail_view(detail, cx);
        }
        let p = &self.packs;
        let render = cx.processor(|s, i: usize, _, cx| {
            if i == 0 {
                return s.pack_header(cx).pb_3().into_any_element();
            }
            if let Some((lane, row)) = s.packs.feed.row(i - 1) {
                let source = SOURCES[lane].legacy().expect("server pack adapter");
                return s.pack_result_row(source, row, cx).into_any_element();
            }
            s.pack_footer(cx).into_any_element()
        });
        let keys = p.list.clone();
        let list_owner = cx.entity_id();
        let key_focus = self.catalog_list_focus.clone();
        div().flex().flex_col().flex_1().min_h_0().child(
            div()
                .id("operator-pack-list")
                .track_focus(&self.catalog_list_focus)
                .tab_stop(true)
                .aria_label("整合包搜索结果")
                .relative()
                .flex_1()
                .min_h_0()
                .capture_key_down(move |e, w, cx| {
                    crate::catalog_feed::page_keys(list_owner, &key_focus, &keys, e, w, cx)
                })
                .child(list(p.list.clone(), render).size_full().pr(px(10.)))
                .vertical_scrollbar(&p.list)
                .child(p.probe.overlay(
                    cx,
                    &p.list,
                    p.feed.generation(),
                    p.feed.len(),
                    1,
                    PACK_STRIDE,
                    Self::apply_pack_viewport,
                )),
        )
    }

    fn pack_header(&self, cx: &Context<Self>) -> Div {
        let filters = crate::ui::row()
            .w_full()
            .items_end()
            .gap_3()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(hint("整合包名称", cx))
                    .child(
                        div()
                            .h(px(38.))
                            .child(Input::new(&self.packs.search).aria_label("整合包名称")),
                    ),
            )
            .child(if self.games.is_some() {
                version_field(
                    &self.packs.filter_picker,
                    "适配 Minecraft 版本",
                    "全部版本",
                    "搜索筛选版本",
                    cx,
                )
                .w(px(194.))
                .flex_shrink_0()
            } else {
                div()
            })
            .child(
                Button::new("search-server-packs")
                    .primary()
                    .h(px(38.))
                    .label("搜索")
                    .on_click(cx.listener(|s, _, _, cx| s.start_pack_search(cx))),
            );
        let mut body = crate::ui::column()
            .w_full()
            .gap_2()
            .child(filters)
            .child(catalog_selection::controls(
                "server-pack-source",
                self.packs.source_choice,
                SOURCES,
                SOURCES,
                Self::choose_pack_sources,
                cx,
            ))
            .children(catalog_feed::search_status(
                &self.packs.feed,
                Self::cancel_pack_search,
                cx,
            ));
        if let Some(e) = &self.packs.manifest_issue {
            body = body.child(error("pack-manifest-error", e, cx)).child(
                div().child(
                    Button::new("reopen-pack-versions")
                        .outline()
                        .label("重读 Minecraft 版本")
                        .on_click(cx.listener(|s, _, _, cx| s.load_pack_manifest(cx))),
                ),
            );
        }
        body
    }

    fn pack_result_row(
        &self,
        source: ResourceSource,
        p: &Arc<ResourceProject>,
        cx: &mut Context<Self>,
    ) -> Div {
        let project = p.clone();
        let key = format!("{}:{}", source.id(), p.project_id);
        div()
            .w_full()
            .h(px(PACK_STRIDE))
            .flex()
            .items_center()
            .gap_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.project_badge(p.icon_url.as_deref(), title(p), px(42.), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title(p).to_owned()),
                    )
                    .child(div().truncate().child(hint(
                        format!(
                            "{} · {}",
                            source_name(source),
                            p.summary.as_deref().unwrap_or("")
                        ),
                        cx,
                    ))),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "{}:{}",
                    source.id(),
                    p.project_id
                )))
                .outline()
                .label("选择版本")
                .accessibility_label(format!("选择版本：{}", title(p)))
                .when_some(
                    self.packs.return_row.as_ref().filter(|(id, _)| *id == key),
                    |b, (_, f)| b.track_focus(f),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.open_pack(source, project.as_ref().clone(), w, cx)
                })),
            )
    }

    fn pack_footer(&self, cx: &Context<Self>) -> Div {
        let mut footer = div().flex().flex_col().h(px(76.)).overflow_hidden();
        if self.packs.feed.limited {
            return footer.child(hint("本次浏览已达到容量上限，请缩小搜索范围。", cx));
        }
        for (i, provider) in SOURCES.iter().copied().enumerate() {
            if !self.packs.feed.selected(i) {
                continue;
            }
            let source = provider.legacy().expect("server pack adapter");
            let lane = &self.packs.feed.lanes[i];
            let mut line = div()
                .h(px(36.))
                .flex()
                .items_center()
                .gap_2()
                .overflow_hidden();
            if lane.limited {
                line = line.child(hint(
                    format!("{} 已到来源浏览上限。", source_name(source)),
                    cx,
                ));
            } else if let Some((offset, issue)) = &lane.issue {
                let offset = *offset;
                line = line
                    .child(
                        Button::new(("retry-pack-source", i))
                            .outline()
                            .label(format!("重试 {}", source_name(source)))
                            .tooltip(format!("重试 {}\n{issue}", source_name(source)))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.load_pack_lane(i, offset, cx)),
                            ),
                    )
                    .child(
                        error(
                            if i == 0 {
                                "modrinth-packs-error"
                            } else {
                                "curseforge-packs-error"
                            },
                            if issue.contains("API key") {
                                "当前构建无法访问这个来源。可选择其他来源。"
                            } else {
                                issue
                            },
                            cx,
                        )
                        .truncate(),
                    );
            } else if lane.pending() {
                line = line.child(hint(format!("正在读取 {}…", source_name(source)), cx));
            } else if lane.page.is_some_and(|p| !p.has_more) && lane.is_empty() {
                line = line.child(hint(
                    format!("{} 没有匹配的整合包。", source_name(source)),
                    cx,
                ));
            }
            footer = footer.child(line);
        }
        footer
    }

    fn detail_view(&self, d: &Detail, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let mut p = panel(cx)
            .child(subtitle(title(&d.project).to_owned()))
            .child(hint(
                if d.source == ResourceSource::CurseForge {
                    "CurseForge · 只显示作者发布了服务端包的发行版。"
                } else {
                    "Modrinth · 按整合包清单安装服务端所需文件。"
                },
                cx,
            ));
        if let Some(file) = &d.chosen {
            p = p.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(subtitle(file_name(file).to_owned()))
                    .child(hint(
                        format!(
                            "Minecraft {} · {}",
                            d.version.as_deref().unwrap_or_default(),
                            release_detail(file)
                        ),
                        cx,
                    ))
                    .child(
                        div().flex().child(
                            Button::new("choose-pack-again")
                                .outline()
                                .label("改选发行版")
                                .disabled(self.writing)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(d) = &mut s.packs.detail {
                                        d.chosen = None;
                                    }
                                    s.reset_terms();
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(self.terms(true, cx)),
            );
        } else {
            if self.games.is_some() {
                p = p.child(
                    version_field(
                        &self.packs.target_picker,
                        "Minecraft 版本",
                        "选择 Minecraft 版本",
                        "搜索 Minecraft 版本",
                        cx,
                    )
                    .max_w(px(420.)),
                );
            }
            if let Some(e) = &self.packs.manifest_issue {
                p = p.child(error("pack-version-error", e, cx)).child(
                    div().child(
                        Button::new("retry-pack-manifest")
                            .outline()
                            .label("重新加载")
                            .on_click(cx.listener(|s, _, _, cx| s.load_pack_manifest(cx))),
                    ),
                );
            }
            p = p.children(d.files.iter().map(|file| {
                let ready = !matches!(
                    file.availability,
                    Availability::SourceRestricted | Availability::NotAdapted
                );
                let choice = file.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(file_name(file).to_owned()),
                            )
                            .child(hint(release_detail(file), cx)),
                    )
                    .child(if ready {
                        div().child(
                            Button::new(SharedString::from(format!(
                                "choose-pack-file:{}",
                                file.file_id
                            )))
                            .outline()
                            .label("选用此发行版")
                            .accessibility_label(format!("选用此发行版：{}", file_name(file)))
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    if let Some(d) = &mut s.packs.detail {
                                        d.chosen = Some(choice.clone());
                                    }
                                    s.reset_terms();
                                    cx.notify();
                                },
                            )),
                        )
                    } else {
                        hint("来源暂不提供可安装文件", cx)
                    })
            }));
            if let Some((offset, e)) = &d.issue {
                let offset = *offset;
                p = p.child(error("pack-release-error", e, cx)).child(
                    div().child(
                        Button::new("retry-pack-files")
                            .outline()
                            .label("重新加载")
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.load_pack_files(offset, cx)),
                            ),
                    ),
                );
            } else if self.waiting {
                p = p.child(hint("正在读取发行版…", cx));
            } else if let Some(page) = &d.files_page {
                if d.files.is_empty() {
                    p = p.child(hint("此页没有适配的整合包发行版。", cx));
                }
                if page.has_more {
                    let next = page.offset + page.limit;
                    p = p.child(
                        div().child(
                            Button::new("more-pack-files")
                                .outline()
                                .label("加载更多发行版")
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.load_pack_files(next, cx)),
                                ),
                        ),
                    );
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div().child(
                    back("back-to-packs", "返回整合包目录")
                        .track_focus(&self.catalog_back)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.stop_read();
                            s.packs.detail = None;
                            s.reset_terms();
                            s.enter_packs(cx);
                            crate::catalog_feed::restore_focus(
                                s.packs.return_row.as_ref().map(|r| r.1.clone()),
                                w,
                                cx,
                            );
                            cx.notify();
                        })),
                ),
            )
            .child(p)
    }
}
