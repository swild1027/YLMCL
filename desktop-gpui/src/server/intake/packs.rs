use super::*;
use create::{Mode, version_field};
use ylmcl_contract::{
    AcquisitionAvailability as Availability, AcquisitionCategory, PageInfo, PageRequest,
    ResourceFile, ResourceFilesRequest, ResourceProject, ResourceQuery, ResourceSource,
    ServerPackChoice,
};

const SOURCES: [ResourceSource; 2] = [ResourceSource::Modrinth, ResourceSource::CurseForge];

fn source_name(source: ResourceSource) -> &'static str {
    match source {
        ResourceSource::Modrinth => "Modrinth",
        ResourceSource::CurseForge => "CurseForge",
    }
}

fn title(project: &ResourceProject) -> &str {
    project.localized_title.as_deref().unwrap_or(&project.title)
}

fn file_name(file: &ResourceFile) -> &str {
    file.version_name.as_deref().unwrap_or(&file.file_name)
}

fn release_detail(file: &ResourceFile) -> String {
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

#[derive(Default)]
struct Lane {
    rows: Vec<ResourceProject>,
    page: Option<PageInfo>,
    issue: Option<(u32, String)>,
    pending: Option<AbortHandle>,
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
    source_picker: Picker,
    filter_picker: Picker,
    target_picker: Picker,
    source: Option<ResourceSource>,
    filter: Option<String>,
    term: String,
    lanes: [Lane; 2],
    sequence: u64,
    detail: Option<Detail>,
    manifest_issue: Option<String>,
}

impl Packs {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Intake>) -> (Self, Vec<Subscription>) {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("例如 ATM10、Better MC"));
        let source_picker = picker::new(w, cx);
        let filter_picker = picker::new(w, cx);
        let target_picker = picker::new(w, cx);
        picker::sync(
            &source_picker,
            [
                Choice::new("", "全部来源", ""),
                Choice::new(SOURCES[0].id(), source_name(SOURCES[0]), ""),
                Choice::new(SOURCES[1].id(), source_name(SOURCES[1]), ""),
            ]
            .into(),
            Some(&String::new()),
            w,
            cx,
        );
        let source = cx.subscribe(&source_picker, |s: &mut Intake, _, event: &Confirm, cx| {
            s.packs.source = SOURCES.into_iter().find(|source| source.id() == event.0);
            s.start_pack_search(cx);
        });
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
                source_picker,
                filter_picker,
                target_picker,
                source: None,
                filter: None,
                term: String::new(),
                lanes: Default::default(),
                sequence: 0,
                detail: None,
                manifest_issue: None,
            },
            vec![source, filter, target, enter],
        )
    }

    fn cancel_lanes(&mut self) {
        self.sequence += 1;
        for lane in &mut self.lanes {
            if let Some(task) = lane.pending.take() {
                task.abort();
            }
        }
    }

    pub(super) fn suspend(&mut self, cx: &mut App) {
        self.cancel_lanes();
        for p in [
            &self.source_picker,
            &self.filter_picker,
            &self.target_picker,
        ] {
            p.update(cx, |p, cx| p.close(cx));
        }
    }
}

impl Drop for Packs {
    fn drop(&mut self) {
        self.cancel_lanes();
    }
}

impl Intake {
    pub(super) fn enter_packs(&mut self, cx: &mut Context<Self>) {
        if self.packs.detail.is_none() {
            for (i, source) in SOURCES.into_iter().enumerate() {
                let lane = &self.packs.lanes[i];
                if self.packs.source.is_none_or(|chosen| chosen == source)
                    && lane.page.is_none()
                    && lane.pending.is_none()
                    && lane.issue.is_none()
                {
                    self.load_pack_lane(i, 0, cx);
                }
            }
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
        self.packs.term = self.packs.search.read(cx).value().trim().to_owned();
        self.packs.cancel_lanes();
        self.packs.lanes = Default::default();
        for (i, source) in SOURCES.into_iter().enumerate() {
            if self.packs.source.is_none_or(|chosen| chosen == source) {
                self.load_pack_lane(i, 0, cx);
            }
        }
    }

    fn load_pack_lane(&mut self, i: usize, offset: u32, cx: &mut Context<Self>) {
        let lane = &mut self.packs.lanes[i];
        if lane.pending.is_some() {
            return;
        }
        lane.issue = None;
        let service = self.service.clone();
        let query = ResourceQuery {
            source: SOURCES[i],
            category: AcquisitionCategory::Modpack,
            search: self.packs.term.clone(),
            game_version: self.packs.filter.clone(),
            loader: None,
            page: PageRequest {
                offset,
                limit: if self.packs.source.is_none() { 9 } else { 18 },
            },
        };
        let sequence = self.packs.sequence;
        let task = self.runtime.spawn(async move {
            service
                .search_server_packs(query)
                .await
                .map_err(|e| e.message)
        });
        lane.pending = Some(task.abort_handle());
        cx.spawn(async move |owner, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = owner.update(cx, |s, cx| {
                if s.packs.sequence != sequence {
                    return;
                }
                let lane = &mut s.packs.lanes[i];
                lane.pending = None;
                match result {
                    Ok(page) => {
                        for row in page.items {
                            if !lane
                                .rows
                                .iter()
                                .any(|other| other.project_id == row.project_id)
                            {
                                lane.rows.push(row);
                            }
                        }
                        lane.page = Some(page.page);
                    }
                    Err(e) => lane.issue = Some((offset, e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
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
        self.packs.suspend(cx);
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
        let filters = panel(cx).child(subtitle("搜索整合包")).child(
            div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap_3()
                .child(
                    div()
                        .min_w(px(180.))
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
                .child(
                    version_field(&self.packs.source_picker, "来源", "全部来源", "", cx)
                        .max_w(px(158.)),
                )
                .child(if self.games.is_some() {
                    version_field(
                        &self.packs.filter_picker,
                        "适配 Minecraft 版本",
                        "全部版本",
                        "搜索筛选版本",
                        cx,
                    )
                    .max_w(px(163.))
                } else {
                    div()
                })
                .child(
                    Button::new("search-server-packs")
                        .primary()
                        .h(px(38.))
                        .label("搜索")
                        .on_click(cx.listener(|s, _, _, cx| s.start_pack_search(cx))),
                ),
        );
        let mut body = div().flex().flex_col().gap_3().child(filters);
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
        body.children(
            SOURCES
                .into_iter()
                .enumerate()
                .filter(|(_, source)| self.packs.source.is_none_or(|chosen| chosen == *source))
                .map(|(i, source)| self.lane_view(i, source, cx)),
        )
    }

    fn lane_view(&self, i: usize, source: ResourceSource, cx: &mut Context<Self>) -> Div {
        let lane = &self.packs.lanes[i];
        let t = cx.theme().clone();
        let mut area = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_2()
            .child(subtitle(source_name(source)))
            .children(lane.rows.iter().map(|p| {
                let project = p.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .py_3()
                    .border_b_1()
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
                                    .child(title(p).to_owned()),
                            )
                            .children(p.summary.clone().map(|text| hint(text, cx))),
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
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.open_pack(source, project.clone(), w, cx)
                        })),
                    )
            }));
        if let Some((offset, e)) = &lane.issue {
            let offset = *offset;
            area = area
                .child(error(
                    if i == 0 {
                        "modrinth-packs-error"
                    } else {
                        "curseforge-packs-error"
                    },
                    e,
                    cx,
                ))
                .child(
                    div().child(
                        Button::new(("retry-pack-source", i))
                            .outline()
                            .label("重试读取")
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.load_pack_lane(i, offset, cx)),
                            ),
                    ),
                );
        } else if lane.pending.is_some() {
            area = area.child(hint("正在读取整合包…", cx));
        } else if let Some(page) = &lane.page {
            if lane.rows.is_empty() {
                area = area.child(hint("没有找到匹配的整合包。", cx));
            }
            if page.has_more {
                let next = page.offset + page.limit;
                area = area.child(
                    div().child(
                        Button::new(("more-packs", i))
                            .outline()
                            .label(format!("加载更多 {}", source_name(source)))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.load_pack_lane(i, next, cx)),
                            ),
                    ),
                );
            }
        }
        area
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
            .child(div().child(
                back("back-to-packs", "返回整合包目录").on_click(cx.listener(|s, _, _, cx| {
                    s.stop_read();
                    s.packs.detail = None;
                    s.reset_terms();
                    s.enter_packs(cx);
                    cx.notify();
                })),
            ))
            .child(p)
    }
}
