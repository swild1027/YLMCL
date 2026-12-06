use super::*;
use create::version_field;
use feed::{Feed, SOURCES, source_name};
use packs::{file_name, release_detail, title};
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionCategory, DependencyKind, PageInfo, PageRequest,
    ResourceFile, ResourceFilesRequest, ResourceProject, ResourceQuery, ResourceSource,
    ServerExtensionChoice,
};
use ylmcl_desktop_host::suite_resources::{self, CatalogTransfers};

mod shelf;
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
            Self::Mod => "模组要与加载器匹配；有些玩法模组也需要玩家安装。",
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
    source: Option<ResourceSource>,
    version: Option<String>,
    loader: String,
    manual: bool,
    term: String,
    input: Entity<InputState>,
    manual_input: Entity<InputState>,
    source_picker: Picker,
    loader_picker: Picker,
    version_picker: Picker,
    file_picker: Picker,
    feed: Feed,
    project: Option<ProjectDetail>,
    transfers: Arc<CatalogTransfers>,
    watch: Option<Task<()>>,
    library: shelf::Library,
    active: Vec<shelf::Progress>,
    writing: bool,
    note: Option<Result<String, String>>,
    manifest_error: Option<String>,
    list: ListState,
    listed: usize,
    art: Entity<crate::catalog_art::Gallery>,
    dependency_names: std::collections::BTreeMap<String, String>,
}

impl Explorer {
    pub fn new(
        runtime: Handle,
        w: &mut Window,
        cx: &mut Context<Intake>,
    ) -> (Self, Vec<Subscription>) {
        let source_picker = picker::new(w, cx);
        let loader_picker = picker::new(w, cx);
        let version_picker = picker::new(w, cx);
        let file_picker = picker::new(w, cx);
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("搜索名称或关键词"));
        let manual_input = cx.new(|cx| InputState::new(w, cx).placeholder("例如 1.21.1"));
        picker::sync(
            &source_picker,
            vec![
                Choice::new("", "全部来源", ""),
                Choice::new(SOURCES[0].id(), source_name(SOURCES[0]), ""),
                Choice::new(SOURCES[1].id(), source_name(SOURCES[1]), ""),
            ],
            Some(&String::new()),
            w,
            cx,
        );
        let source = cx.subscribe(&source_picker, |s: &mut Intake, _, e: &Confirm, cx| {
            s.extensions.source = SOURCES.into_iter().find(|x| x.id() == e.0);
            s.query_extensions(cx);
        });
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
        let art = crate::catalog_art::shared(runtime, cx);
        let on_art = cx.observe(&art, |s: &mut Intake, _, cx| {
            if s.page == Some(Page::Resources) {
                cx.notify();
            }
        });
        let mut subscriptions = vec![source, loader, version, release, on_art];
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
                source: None,
                version: None,
                loader: "paper".into(),
                manual: false,
                term: String::new(),
                input,
                manual_input,
                source_picker,
                loader_picker,
                version_picker,
                file_picker,
                feed: Default::default(),
                project: None,
                transfers: Arc::default(),
                watch: None,
                library: Default::default(),
                active: Vec::new(),
                writing: false,
                note: None,
                manifest_error: None,
                list: ListState::new(0, ListAlignment::Top, px(180.)),
                listed: 0,
                art,
                dependency_names: Default::default(),
            },
            subscriptions,
        )
    }

    pub fn suspend(&mut self, cx: &mut App) {
        self.feed.suspend();
        self.watch = None;
        for p in [
            &self.source_picker,
            &self.loader_picker,
            &self.version_picker,
            &self.file_picker,
        ] {
            p.update(cx, |s, cx| s.close(cx));
        }
    }

    fn replace_count(&mut self) {
        let rows = self.feed.lanes.iter().map(|lane| lane.rows.len()).sum();
        self.list.splice(0..self.listed, rows);
        self.listed = rows;
    }

    fn append_count(&mut self, i: usize, old: usize) {
        let new = self.feed.lanes[i].rows.len();
        let start = if i == 0 {
            old
        } else {
            self.feed.lanes[0].rows.len() + old
        };
        if new > old {
            self.list.splice(start..start, new - old);
            self.listed += new - old;
        }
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
            self.extensions.feed.clear();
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
            if self.extensions.project.is_none() {
                for (i, source) in SOURCES.into_iter().enumerate() {
                    let lane = &self.extensions.feed.lanes[i];
                    if self.extensions.source.is_none_or(|filter| filter == source)
                        && !lane.pending()
                        && lane.page.is_none()
                        && lane.issue.is_none()
                    {
                        self.load_extension_lane(i, 0, cx);
                    }
                }
            }
            if self.games.is_none() && self.extensions.project.is_none() {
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
        self.extensions.note = None;
        self.extensions.feed.clear();
        self.extensions.replace_count();
        for (i, source) in SOURCES.into_iter().enumerate() {
            if self.extensions.source.is_none_or(|f| f == source) {
                self.load_extension_lane(i, 0, cx);
            }
        }
        cx.notify();
    }

    fn load_extension_lane(&mut self, i: usize, offset: u32, cx: &mut Context<Self>) {
        let service = self.service.clone();
        let e = &mut self.extensions;
        let q = ResourceQuery {
            source: SOURCES[i],
            category: if e.group == Group::Data {
                AcquisitionCategory::DataPack
            } else {
                AcquisitionCategory::Mod
            },
            search: e.term.clone(),
            game_version: e.version.clone(),
            loader: Some(e.loader.clone()),
            page: PageRequest {
                offset,
                limit: if e.source.is_none() { 6 } else { 12 },
            },
        };
        e.feed.begin(
            i,
            offset,
            async move {
                service
                    .search_server_extensions(q)
                    .await
                    .map_err(|e| e.message)
            },
            &self.runtime,
            |s, cx, rev, lane, offset, result| {
                let e = &mut s.extensions;
                let before = e.feed.lanes[lane].rows.len();
                if e.feed.receive(rev, lane, offset, result) {
                    e.append_count(lane, before);
                    cx.notify();
                }
            },
            cx,
        );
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
        self.extensions.feed.suspend();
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
        self.read_extension_files(0, cx);
        cx.notify();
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
            .map(|d| d.project_id.clone())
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
