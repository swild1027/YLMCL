use super::*;
use crate::{
    catalog_feed,
    catalog_selection::{self, Choice as SourceChoice, Scope as SourceScope, Selections},
};
use create::version_field;
use feed::{Feed, Viewport, ViewportProbe};
use ylmcl_app::catalog_provider::{
    CatalogProvider, CatalogQuery, SERVER_EXTENSION_PROVIDERS as SOURCES,
};

mod hosted;

const EXTENSION_STRIDE: f32 = 88.;
use packs::{file_name, release_detail, title};
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionCategory, DependencyKind, PageInfo, PageRequest,
    ResourceFile, ResourceFilesRequest, ResourceProject, ResourceSource, ServerExtensionChoice,
};
use ylmcl_desktop_host::suite_resources::{self, CatalogTransfers};

mod shelf;
#[cfg(test)]
mod source_tests;
mod view;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::server) struct Target {
    id: Option<String>,
    name: String,
    kind: String,
    version: Option<String>,
    remote: bool,
}

impl Target {
    pub(in crate::server) fn from_workspace(s: &Workspace) -> Self {
        let Some(row) = s.selected_row() else {
            return Self::default();
        };
        Self {
            id: Some(row.id.clone()),
            name: row.name.clone(),
            kind: s
                .details
                .as_ref()
                .map_or(row.kind.as_str(), |d| d.details.kind.as_str())
                .to_ascii_lowercase(),
            version: s.details.as_ref().and_then(|d| d.details.version.clone()),
            remote: row.provider.is_some(),
        }
    }

    fn loader_compatible(&self, loader: &str) -> bool {
        !self.remote
            && self.id.is_some()
            && loader != "datapack"
            && (self.kind == loader
                || self.kind == "paper" && Group::Plugin.loaders().contains(&loader))
    }

    fn stage_for(&self, loader: &str, game: &str) -> Option<&str> {
        self.id
            .as_deref()
            .filter(|_| self.loader_compatible(loader) && self.version.as_deref() == Some(game))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Plugin,
    Mod,
    Data,
}

impl Group {
    fn loaders(self) -> &'static [&'static str] {
        match self {
            Self::Plugin => &["paper", "spigot", "bukkit"],
            Self::Mod => &["fabric", "forge", "neoforge"],
            Self::Data => &["datapack"],
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Plugin => "服务端插件",
            Self::Mod => "服务端模组",
            Self::Data => "数据包",
        }
    }
    fn about(self) -> &'static str {
        match self {
            Self::Plugin => "给插件服添加命令、权限或管理工具，玩家通常不必另装插件。",
            Self::Mod => "请核对加载器。部分模组也需要玩家安装。",
            Self::Data => "这里只下载 ZIP，不会替你选择或改动任何世界。",
        }
    }
}

#[derive(Clone)]
struct FileTarget {
    project_id: String,
    pin: Option<String>,
    label: String,
}

struct ProjectDetail {
    project: ResourceProject,
    source: ResourceSource,
    game: Option<String>,
    files: Vec<ResourceFile>,
    page: Option<PageInfo>,
    error: Option<(u32, String)>,
    title: Option<String>,
    trail: Vec<FileTarget>,
}

impl ProjectDetail {
    fn request(&self) -> (&str, Option<&str>) {
        self.trail
            .last()
            .map_or((self.project.project_id.as_str(), None), |d| {
                (d.project_id.as_str(), d.pin.as_deref())
            })
    }
}

pub(super) struct Explorer {
    target: Target,
    target_lookup: Option<String>,
    user_filters: bool,
    saved: bool,
    group: Group,
    sources: Selections,
    version: Option<String>,
    loader: String,
    manual: bool,
    term: String,
    input: Entity<InputState>,
    manual_input: Entity<InputState>,
    loader_picker: Picker,
    version_picker: Picker,
    file_picker: Picker,
    feed: Feed,
    project: Option<ProjectDetail>,
    hosted_project: Option<hosted::Detail>,
    return_row: Option<(String, FocusHandle)>,
    transfers: Arc<CatalogTransfers>,
    watch: Option<Task<()>>,
    library: shelf::Library,
    active: Vec<shelf::Progress>,
    writing: bool,
    note: Option<Result<String, String>>,
    manifest_error: Option<String>,
    list: ListState,
    probe: ViewportProbe,
    art_range: std::ops::Range<usize>,
    art: Entity<crate::catalog_art::Gallery>,
    dependency_names: std::collections::BTreeMap<String, String>,
}

impl Explorer {
    pub fn new(
        runtime: Handle,
        w: &mut Window,
        cx: &mut Context<Intake>,
    ) -> (Self, Vec<Subscription>) {
        let loader_picker = picker::new(w, cx);
        let version_picker = picker::new(w, cx);
        let file_picker = picker::new(w, cx);
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("搜索名称或关键词"));
        let manual_input = cx.new(|cx| InputState::new(w, cx).placeholder("例如 1.21.1"));
        let loader = cx.subscribe(&loader_picker, |s: &mut Intake, _, e: &Confirm, cx| {
            if s.extensions.group.loaders().contains(&e.0.as_str()) {
                s.extensions.loader = e.0.clone();
                s.query_extensions(cx);
            }
        });
        let version = cx.subscribe(&version_picker, |s: &mut Intake, _, e: &Confirm, cx| {
            s.extensions.manual = e.0 == "@manual";
            if s.extensions.manual {
                cx.notify();
            } else {
                s.extensions.version = (!e.0.is_empty()).then(|| e.0.clone());
                s.query_extensions(cx);
            }
        });
        let release = cx.subscribe(&file_picker, |s: &mut Intake, _, e: &Confirm, cx| {
            if let Some(d) = &mut s.extensions.project
                && d.trail.is_empty()
            {
                d.game = Some(e.0.clone());
                s.read_extension_files(0, cx);
            }
        });
        let art = crate::catalog_art::for_viewport(runtime, cx);
        let mut sources = Selections::default();
        for scope in [
            SourceScope::ServerPlugin,
            SourceScope::ServerMod,
            SourceScope::ServerData,
        ] {
            sources.set(scope, catalog_selection::preference(scope, cx));
        }
        let on_art = cx.observe(&art, |s: &mut Intake, gallery, cx| {
            let e = &s.extensions;
            let visible = if s.browsing_packs() {
                Some(&s.packs.feed)
            } else if s.page == Some(Page::Resources) {
                if e.saved || e.has_project() {
                    cx.notify();
                    return;
                }
                Some(&e.feed)
            } else {
                None
            };
            if visible.is_some_and(|feed| {
                e.art_range
                    .clone()
                    .filter_map(|i| feed.row(i))
                    .filter_map(|(_, p)| p.icon_url.as_deref())
                    .any(|url| gallery.read(cx).changed(url))
            }) {
                cx.notify();
            }
        });
        let mut subscriptions = vec![loader, version, release, on_art];
        for field in [&input, &manual_input] {
            subscriptions.push(
                cx.subscribe(field, |s: &mut Intake, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::PressEnter { .. }) {
                        s.query_extensions(cx);
                    }
                }),
            );
        }
        (
            Self {
                target: Target::default(),
                target_lookup: None,
                user_filters: false,
                saved: false,
                group: Group::Plugin,
                sources,
                version: None,
                loader: "paper".into(),
                manual: false,
                term: String::new(),
                input,
                manual_input,
                loader_picker,
                version_picker,
                file_picker,
                feed: {
                    let mut feed = Feed::new(SOURCES);
                    let choice = catalog_selection::preference(SourceScope::ServerPlugin, cx);
                    feed.reset(choice.effective(SOURCES), false);
                    feed
                },
                project: None,
                hosted_project: None,
                return_row: None,
                transfers: Arc::default(),
                watch: None,
                library: Default::default(),
                active: Vec::new(),
                writing: false,
                note: None,
                manifest_error: None,
                list: ListState::new(0, ListAlignment::Top, px(180.)),
                probe: ViewportProbe::default(),
                art_range: 0..0,
                art,
                dependency_names: Default::default(),
            },
            subscriptions,
        )
    }

    pub fn suspend(&mut self, cx: &mut App) {
        self.feed.suspend();
        self.watch = None;
        for p in [&self.loader_picker, &self.version_picker, &self.file_picker] {
            p.update(cx, |s, cx| s.close(cx));
        }
    }

    fn has_project(&self) -> bool {
        self.project.is_some() || self.hosted_project.is_some()
    }

    fn scope(&self) -> SourceScope {
        match self.group {
            Group::Plugin => SourceScope::ServerPlugin,
            Group::Mod => SourceScope::ServerMod,
            Group::Data => SourceScope::ServerData,
        }
    }

    fn eligible(&self) -> impl Iterator<Item = CatalogProvider> + '_ {
        SOURCES
            .iter()
            .copied()
            .filter(|p| p.supports_server_extension(&self.loader))
    }

    fn source_choice(&self) -> SourceChoice {
        self.sources.choice(self.scope(), "all")
    }

    fn reset_feed(&mut self) {
        let choice = self.source_choice();
        let active =
            catalog_selection::ProviderSet::of(self.eligible().filter(|&p| choice.allows(p)));
        self.feed.reset(active, !self.term.is_empty());
    }

    fn replace_count(&mut self) {
        self.list.reset(self.feed.len());
    }

    fn default_group(&self) -> Group {
        if self.target.kind == "vanilla" && !self.target.remote {
            Group::Data
        } else if Group::Mod.loaders().contains(&self.target.kind.as_str()) {
            Group::Mod
        } else {
            Group::Plugin
        }
    }
}

fn loader_label(value: &str) -> &str {
    match value {
        "vanilla" => "原版",
        "paper" => "Paper",
        "spigot" => "Spigot",
        "bukkit" => "Bukkit",
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "datapack" => "数据包",
        s => s,
    }
}

fn can_acquire(
    file: &ResourceFile,
    source: ResourceSource,
    group: Group,
    loader: &str,
    game: &str,
) -> Option<ServerExtensionChoice> {
    if matches!(
        file.availability,
        AcquisitionAvailability::SourceRestricted | AcquisitionAvailability::NotAdapted
    ) {
        return None;
    }
    let hash = file
        .checksum
        .as_ref()
        .filter(|p| p.algorithm.eq_ignore_ascii_case("sha1"))?;
    let offered = match loader {
        "paper" => &["paper", "spigot", "bukkit"][..],
        "spigot" => &["spigot", "bukkit"][..],
        _ => std::slice::from_ref(&loader),
    };
    let exact = if source == ResourceSource::CurseForge
        && group == Group::Plugin
        && file.loaders.is_empty()
    {
        loader
    } else {
        offered
            .iter()
            .copied()
            .find(|l| file.loaders.iter().any(|f| f == l))?
    };
    Some(ServerExtensionChoice {
        source,
        project_id: file.project_id.clone(),
        file_id: file.file_id.clone(),
        game_version: game.to_owned(),
        loader: exact.to_owned(),
        sha1: hash.value.clone(),
        file_name: file.file_name.clone(),
    })
}

impl Intake {
    pub(in crate::server) fn set_extension_target(
        &mut self,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.extensions.target != target;
        if !changed {
            return;
        }
        let identity_changed = self.extensions.target.id != target.id;
        if identity_changed {
            self.extensions.target_lookup = None;
        }
        let initialized_context = self.extensions.target.version.is_none()
            && target.version.is_some()
            && self.extensions.version.is_none()
            && !self.extensions.user_filters;
        self.extensions.target = target;
        if identity_changed || initialized_context {
            self.extensions.user_filters = false;
            self.extensions.group = self.extensions.default_group();
            self.reset_extension_loader(w, cx);
            self.extensions.version = self.extensions.target.version.clone();
            self.extensions.manual = false;
            self.extensions.project = None;
            self.extensions.hosted_project = None;
            self.extensions.return_row = None;
            self.extensions.reset_feed();
            self.clear_extension_art(cx);
            self.extensions.replace_count();
            self.extensions.library = Default::default();
            self.sync_extension_pickers(w, cx);
            if self.page == Some(Page::Resources) {
                self.enter_extensions(cx);
            }
        }
    }

    fn reset_extension_loader(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let offered = self.extensions.group.loaders();
        self.extensions.loader = if offered.contains(&self.extensions.target.kind.as_str()) {
            self.extensions.target.kind.clone()
        } else {
            offered[0].into()
        };
        picker::sync(
            &self.extensions.loader_picker,
            offered
                .iter()
                .map(|v| Choice::new(*v, loader_label(v), ""))
                .collect(),
            Some(&self.extensions.loader),
            w,
            cx,
        );
    }

    pub(super) fn enter_extensions(&mut self, cx: &mut Context<Self>) {
        self.observe_extensions(cx);
        self.refresh_extension_target(cx);
        if self.extensions.saved {
            self.read_extension_library(cx);
        } else {
            self.sync_extensions_later(cx);
            if !self.extensions.has_project() {
                self.prefetch_extensions(cx);
            }
            if self.games.is_none() && !self.extensions.has_project() {
                self.load_extension_games(cx);
            } else if self
                .extensions
                .project
                .as_ref()
                .is_some_and(|d| d.page.is_none() && d.error.is_none() && d.game.is_some())
            {
                self.read_extension_files(0, cx);
            }
        }
    }

    fn refresh_extension_target(&mut self, cx: &mut Context<Self>) {
        let target = &self.extensions.target;
        let Some(id) = target.id.clone().filter(|id| {
            !target.remote
                && target.version.is_none()
                && self.extensions.target_lookup.as_ref() != Some(id)
        }) else {
            return;
        };
        self.extensions.target_lookup = Some(id.clone());
        let data = self.data.clone();
        let window = self.window;
        let future = self.runtime.spawn_blocking({
            let id = id.clone();
            move || rpc::<Details>(&data, &id, "details")
        });
        cx.spawn(async move |entity, cx| {
            let result = future.await.map_err(|e| e.to_string()).and_then(|x| x);
            let _ = window.update(cx, |_, w, cx| {
                let _ = entity.update(cx, |s, cx| {
                    if s.page != Some(Page::Resources)
                        || s.extensions.target.id.as_ref() != Some(&id)
                    {
                        return;
                    }
                    match result {
                        Ok(facts) => {
                            let mut target = s.extensions.target.clone();
                            target.kind = facts.kind.to_ascii_lowercase();
                            target.version = facts.version;
                            s.set_extension_target(target, w, cx);
                        }
                        Err(e) => {
                            s.extensions.note =
                                Some(Err(format!("未能读取服务器配置：{e}。仍可手动查找资源。")))
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn load_extension_games(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        self.extensions.manifest_error = None;
        self.load(
            async move { official_versions(&service).await },
            |s, r, w, cx| {
                match r {
                    Ok(rows) => {
                        s.games = Some(rows);
                        s.sync_extension_pickers(w, cx);
                    }
                    Err(e) => s.extensions.manifest_error = Some(e),
                }
                cx.notify();
            },
            cx,
        );
    }

    fn sync_extensions_later(&self, cx: &mut Context<Self>) {
        let window = self.window;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.page == Some(Page::Resources) {
                        s.sync_extension_pickers(w, cx);
                    }
                });
            });
        });
    }

    fn sync_extension_pickers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let e = &self.extensions;
        let loaders = e
            .group
            .loaders()
            .iter()
            .map(|v| Choice::new(*v, loader_label(v), ""))
            .collect();
        picker::sync(&e.loader_picker, loaders, Some(&e.loader), w, cx);
        let games = self.games.as_deref().unwrap_or_default();
        let mut rows = vec![Choice::new("", "全部 MC 版本", "")];
        let releases = games.iter().filter(|v| v.channel == Channel::Release);
        for v in [&e.target.version, &e.version].into_iter().flatten() {
            if !releases.clone().any(|item| &item.id == v) && !rows.iter().any(|r| &r.value == v) {
                rows.push(Choice::new(v, v, "当前上下文"));
            }
        }
        rows.extend(version_choices(releases));
        rows.push(Choice::new("@manual", "手动输入版本…", ""));
        let value = if e.manual {
            Some("@manual".into())
        } else {
            Some(e.version.clone().unwrap_or_default())
        };
        picker::sync(&e.version_picker, rows, value.as_ref(), w, cx);
        if let Some(d) = &e.project {
            let versions = &d.project.game_versions;
            let extra = d.source == ResourceSource::CurseForge || versions.is_empty();
            let mut rows =
                version_choices(games.iter().filter(|v| {
                    versions.contains(&v.id) || (extra && v.channel == Channel::Release)
                }));
            for v in d.game.iter().chain(versions) {
                if !rows.iter().any(|r| &r.value == v) {
                    rows.push(Choice::new(v, v, ""));
                }
            }
            picker::sync(&e.file_picker, rows, d.game.as_ref(), w, cx);
        }
    }

    fn query_extensions(&mut self, cx: &mut Context<Self>) {
        if self.page != Some(Page::Resources) || self.extensions.saved {
            return;
        }
        self.extensions.user_filters = true;
        self.sync_extensions_later(cx);
        if self.extensions.manual {
            let v = self
                .extensions
                .manual_input
                .read(cx)
                .value()
                .trim()
                .chars()
                .take(64)
                .collect::<String>();
            self.extensions.version = (!v.is_empty()).then_some(v);
        }
        self.extensions.term = self
            .extensions
            .input
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(150)
            .collect();
        self.extensions.project = None;
        self.extensions.hosted_project = None;
        self.extensions.note = None;
        self.extensions.return_row = None;
        self.extensions.reset_feed();
        self.clear_extension_art(cx);
        self.extensions.replace_count();
        self.prefetch_extensions(cx);
        cx.notify();
    }

    fn choose_extension_sources(&mut self, choice: SourceChoice, cx: &mut Context<Self>) {
        let scope = self.extensions.scope();
        self.extensions.sources.set(scope, choice);
        catalog_selection::save(scope, choice, cx);
        self.query_extensions(cx);
    }

    fn apply_extension_rows(&mut self, old: usize) {
        let added = self.extensions.feed.len() - old;
        if added != 0 {
            self.extensions.list.splice(old..old, added);
        }
    }

    fn flush_extensions(&mut self, generation: u64, cx: &mut Context<Self>) {
        let old = self.extensions.feed.len();
        if self.extensions.feed.flush_rank(generation) {
            self.apply_extension_rows(old);
            if self.extensions.feed.len() == old {
                self.prefetch_extensions(cx);
            }
            cx.notify();
        }
    }

    fn cancel_extension_search(&mut self, cx: &mut Context<Self>) {
        let old = self.extensions.feed.len();
        self.extensions.feed.cancel();
        self.apply_extension_rows(old);
        cx.notify();
    }

    fn load_extension_lane(&mut self, i: usize, offset: u32, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let e = &mut self.extensions;
        let base = if e.feed.selected_count() > 1 { 8 } else { 16 };
        let Some(page) = e.feed.page_request(i, offset, base, EXTENSION_STRIDE) else {
            return;
        };
        let provider = SOURCES[i];
        let category = if e.group == Group::Data {
            AcquisitionCategory::DataPack
        } else {
            AcquisitionCategory::Mod
        };
        let term = e.term.clone();
        let game = e.version.clone();
        let loader = e.loader.clone();
        e.feed.begin(
            i,
            page,
            async move {
                service
                    .search_server_catalog_provider(
                        provider,
                        CatalogQuery {
                            category,
                            plugins: matches!(loader.as_str(), "paper" | "spigot" | "bukkit"),
                            search: term,
                            game_version: game,
                            loader: Some(loader),
                            page,
                        },
                    )
                    .await
                    .map_err(|e| e.message)
            },
            &self.runtime,
            |s, cx, ticket, result| {
                let old = s.extensions.feed.len();
                if s.extensions.feed.receive(ticket, result) {
                    s.apply_extension_rows(old);
                    catalog_feed::defer_rank(&mut s.extensions.feed, Self::flush_extensions, cx);
                    if s.extensions.feed.len() == old {
                        s.prefetch_extensions(cx);
                    }
                    cx.notify();
                }
            },
            cx,
        );
    }

    fn apply_extension_viewport(
        &mut self,
        generation: u64,
        viewport: Viewport,
        cx: &mut Context<Self>,
    ) {
        if self.page == Some(Page::Resources)
            && !self.extensions.saved
            && !self.extensions.has_project()
            && self.extensions.feed.observe(generation, viewport)
        {
            self.update_visible_badges(viewport, cx);
            self.prefetch_extensions(cx);
        }
    }

    // A single viewport belongs to this intake. Switching catalogue kind
    // releases the old rows and cannot start a whole-page image sweep.
    pub(super) fn update_visible_badges(&mut self, viewport: Viewport, cx: &mut Context<Self>) {
        let feed = if self.browsing_packs() {
            &self.packs.feed
        } else {
            &self.extensions.feed
        };
        let warm = viewport.first.saturating_sub(1)..(viewport.end + 3).min(feed.len());
        let visible = viewport.first..viewport.end;
        let requested = visible
            .clone()
            .chain(warm.clone().filter(|i| !visible.contains(i)))
            .filter_map(|i| {
                let (_, row) = feed.row(i)?;
                Some((row.icon_url.as_deref()?, visible.contains(&i)))
            });
        let id = cx.entity_id();
        self.extensions
            .art
            .update(cx, |a, cx| a.set_viewport(id, requested, cx));
        self.extensions.art_range = warm;
    }

    pub(super) fn clear_extension_art(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        self.extensions.art_range = 0..0;
        self.extensions.art.update(cx, |a, _| a.remove_viewport(id));
    }

    fn prefetch_extensions(&mut self, cx: &mut Context<Self>) {
        if self.page != Some(Page::Resources)
            || self.extensions.saved
            || self.extensions.has_project()
        {
            return;
        }
        catalog_feed::defer_rank(&mut self.extensions.feed, Self::flush_extensions, cx);
        for i in 0..SOURCES.len() {
            if let Some(offset) = self.extensions.feed.demand(i) {
                self.load_extension_lane(i, offset, cx);
            }
        }
    }

    fn open_extension(
        &mut self,
        source: ResourceSource,
        project: ResourceProject,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if project.source_id != source.id() {
            return;
        }
        self.stop_read();
        self.extensions.hosted_project = None;
        self.extensions.return_row = Some((
            format!("{}:{}", source.id(), project.project_id),
            cx.focus_handle(),
        ));
        self.extensions.feed.suspend();
        self.clear_extension_art(cx);
        self.extensions.dependency_names.clear();
        let preferred = self
            .extensions
            .version
            .clone()
            .or_else(|| {
                self.games.as_ref().and_then(|rows| {
                    rows.iter()
                        .find(|v| project.game_versions.contains(&v.id))
                        .map(|v| v.id.clone())
                })
            })
            .or_else(|| project.game_versions.first().cloned());
        self.extensions.project = Some(ProjectDetail {
            source,
            project,
            game: preferred,
            files: Vec::new(),
            page: None,
            error: None,
            title: None,
            trail: Vec::new(),
        });
        self.sync_extension_pickers(w, cx);
        self.catalog_back.focus(w, cx);
        self.read_extension_files(0, cx);
        cx.notify();
    }

    fn extension_editions(&self, current: &ResourceProject, cx: &Context<Self>) -> Option<Div> {
        let editions = self.extensions.feed.editions(current);
        if editions.len() < 2 {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(hint("其他发行源", cx))
                .children(
                    editions
                        .iter()
                        .filter(|row| row.source_id != current.source_id)
                        .filter_map(|row| {
                            let provider = CatalogProvider::find(&row.source_id)?;
                            let row = row.clone();
                            Some(
                                Button::new(SharedString::from(format!(
                                    "server-edition:{}",
                                    provider.id()
                                )))
                                .outline()
                                .label(provider.label())
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        let anchor = s.extensions.return_row.clone();
                                        if let Some(source) = provider.legacy() {
                                            s.open_extension(source, row.as_ref().clone(), w, cx);
                                        } else {
                                            s.open_hosted_project(
                                                provider,
                                                row.as_ref().clone(),
                                                w,
                                                cx,
                                            );
                                        }
                                        s.extensions.return_row = anchor;
                                    },
                                )),
                            )
                        }),
                ),
        )
    }

    fn read_extension_files(&mut self, offset: u32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.extensions.project else {
            return;
        };
        let Some(game) = d.game.clone() else {
            return;
        };
        let (project, pin) = d.request();
        let pin = pin.map(str::to_owned);
        let query = ResourceFilesRequest {
            source: d.source,
            project_id: project.into(),
            game_version: game,
            loader: Some(self.extensions.loader.clone()),
            page: PageRequest { offset, limit: 18 },
        };
        d.error = None;
        if offset == 0 {
            d.files.clear();
            d.page = None;
            d.title = None;
        }
        let service = self.service.clone();
        self.load(
            async move {
                service
                    .server_extension_files(query, pin.as_deref())
                    .await
                    .map_err(|e| e.message)
            },
            move |s, r, _, cx| {
                if let Some(d) = &mut s.extensions.project {
                    match r {
                        Ok((title, files)) => {
                            d.title = Some(title);
                            for file in files.files {
                                if !d.files.iter().any(|row| row.file_id == file.file_id) {
                                    d.files.push(file);
                                }
                            }
                            d.page = Some(files.page);
                        }
                        Err(e) => d.error = Some((offset, e)),
                    }
                }
                s.name_dependencies(cx);
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    fn name_dependencies(&self, cx: &mut Context<Self>) {
        let Some(detail) = &self.extensions.project else {
            return;
        };
        let ids = detail
            .files
            .iter()
            .flat_map(|f| &f.dependencies)
            .filter(|d| matches!(d.kind, DependencyKind::Required | DependencyKind::Optional))
            .filter_map(|d| d.project_id.clone())
            .take(96)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|id| !self.extensions.dependency_names.contains_key(id))
            .take(32)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let service = self.service.clone();
        let source = detail.source;
        let generation = self.read_id;
        let task = self
            .runtime
            .spawn(async move { service.server_dependency_titles(&ids, source).await });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(names)) = task.await {
                let _ = view.update(cx, |s, cx| {
                    if s.read_id == generation && s.page == Some(Page::Resources) {
                        s.extensions.dependency_names.extend(names);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn use_extension(
        &mut self,
        choice: &ServerExtensionChoice,
        stage: bool,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .extensions
            .target
            .stage_for(&choice.loader, &choice.game_version);
        if stage && target.is_none() {
            return;
        }
        let action = json!({"op":"extensionAcquire","choice":choice,"id":target,"stage":stage});
        let message = if stage {
            format!(
                "{} 已加入「{}」的待执行改动，尚未安装。",
                choice.file_name, self.extensions.target.name
            )
        } else {
            format!(
                "已下载并校验 {}。文件仅保存在本机下载库。",
                choice.file_name
            )
        };
        self.extension_action(action, message, cx);
    }
}
