mod exclusions;
mod picker_scope;
mod prism_copy;
mod results;
mod view;

use crate::{
    file_work::FileWork,
    picker::{self, Choice, Confirm, Picker},
};
use gpui_kit::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use ylmcl_app::AppService;
use ylmcl_contract::{
    AddVersionRootRequest, CancelVersionScanRequest, GameLayout, GameLocation, GameSearchReport,
    GameSearchRequest, ListVersionPoolsResponse, VersionPoolKind, VersionPoolSnapshot,
    VersionScanStatus,
};

const ALL: &str = "all";
const MANAGED: &str = "managed";

/// A double-click preview must not automatically discover existing game data.
pub(crate) struct IsolatedPreview;
impl Global for IsolatedPreview {}

pub(crate) enum Changed {
    Import,
    DroppedPrism(String, PathBuf),
    CopyStarted(String),
    Filter,
    Registry,
    Added,
}
impl EventEmitter<Changed> for Discovery {}

pub(crate) struct Discovery {
    service: Arc<AppService>,
    files: FileWork,
    window: AnyWindowHandle,
    source: Picker,
    _source_change: Subscription,
    selected: String,
    members: HashSet<String>,
    snapshot: Option<ListVersionPoolsResponse>,
    pool_error: Option<String>,
    error: Option<String>,
    notice: Option<String>,
    loading: bool,
    refresh_pending: bool,
    busy: bool,
    bootstrapped: bool,
    scan: Option<VersionScanStatus>,
    scan_id: Option<String>,
    ignored_candidates: Option<String>,
    show_preview_pools: bool,
    watching: Option<Task<()>>,
    report: GameSearchReport,
    // Stable indices into report.locations. Never duplicate paths or metadata for filtering.
    candidates: Vec<usize>,
    find: Entity<component::input::InputState>,
    _find_change: Subscription,
    matching: Vec<usize>,
    location_filter: results::Filter,
    candidate_scroll: UniformListScrollHandle,
    tools: crate::disclosure::Disclosure,
    issues: crate::disclosure::Disclosure,
    dropped_prism: Option<PathBuf>,
    change_scope: bool,
    coverage_open: bool,
    cancelling: bool,
}

impl Discovery {
    pub(crate) fn new(
        service: Arc<AppService>,
        files: FileWork,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let source = picker::new(w, cx);
        let source_change = cx.subscribe(&source, |s: &mut Self, _, Confirm(id), cx| {
            s.selected.clone_from(id);
            s.rebuild_members();
            cx.emit(Changed::Filter);
            cx.notify();
        });
        let find = cx
            .new(|cx| component::input::InputState::new(w, cx).placeholder("筛选名称、版本或位置"));
        let find_change = cx.subscribe(&find, |s: &mut Self, _, e, cx| {
            if matches!(e, component::input::InputEvent::Change) {
                s.narrow_results(cx, true);
                cx.notify();
            }
        });
        let mut this = Self {
            service,
            files,
            window: w.window_handle(),
            source,
            _source_change: source_change,
            selected: ALL.into(),
            members: HashSet::new(),
            snapshot: None,
            pool_error: None,
            error: None,
            notice: None,
            loading: false,
            refresh_pending: false,
            busy: false,
            bootstrapped: false,
            scan: None,
            scan_id: None,
            ignored_candidates: None,
            show_preview_pools: false,
            watching: None,
            report: Default::default(),
            find,
            _find_change: find_change,
            matching: Vec::new(),
            location_filter: Default::default(),
            candidates: Vec::new(),
            candidate_scroll: Default::default(),
            tools: Default::default(),
            issues: Default::default(),
            dropped_prism: None,
            change_scope: false,
            coverage_open: false,
            cancelling: false,
        };
        this.sync_source(w, cx);
        this
    }

    pub(crate) fn bootstrap(&mut self, cx: &mut Context<Self>) {
        if cx.has_global::<IsolatedPreview>() || self.bootstrapped || self.busy {
            return;
        }
        self.bootstrapped = true;
        self.run(
            cx,
            |service| {
                let boot = service.version_scan_bootstrap()?;
                if let Some(status) = boot.active_scan {
                    return Ok(Some(status.scan_id));
                }
                if boot.should_auto_scan {
                    let started = service.start_game_search(GameSearchRequest::Common)?;
                    return Ok(Some(started.scan_id));
                }
                Ok(None)
            },
            |s, id, _, cx| {
                if let Some(id) = id {
                    s.follow(id, cx);
                }
            },
        );
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.refresh_pending = true;
            return;
        }
        self.loading = true;
        self.pool_error = None;
        cx.notify();
        let service = self.service.clone();
        let job = self.files.run(move || service.list_version_pools());
        let window = self.window;
        cx.spawn(async move |panel, cx| {
            let result = job.await.and_then(|v| v.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                panel.update(cx, |s, cx| {
                    s.loading = false;
                    // A read begun before a registry transaction cannot replace
                    // its newly published folder or exclusions snapshot.
                    if std::mem::take(&mut s.refresh_pending) {
                        s.refresh(cx);
                        return;
                    }
                    match result {
                        Ok(mut snapshot) => {
                            if s.watching.is_none()
                                && let Some(active) = snapshot.active_scan.take()
                            {
                                if active.state.is_terminal() {
                                    s.scan = Some(active);
                                } else {
                                    s.follow(active.scan_id, cx);
                                }
                            }
                            if s.watching.is_none() {
                                s.show_preview_pools = false;
                            }
                            snapshot.active_scan = None;
                            s.snapshot = Some(snapshot);
                            s.sync_source(w, cx);
                            s.rebuild_candidates(cx);
                        }
                        Err(e) => s.pool_error = Some(e),
                    }
                    cx.emit(Changed::Filter);
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn run<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&AppService) -> Result<T, ylmcl_contract::CommandError> + Send + 'static,
        finish: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();
        let service = self.service.clone();
        let job = self.files.run(move || work(&service));
        let window = self.window;
        cx.spawn(async move |panel, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                panel.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(value) => finish(s, value, w, cx),
                        Err(e) => {
                            s.error = Some(e);
                            s.cancelling = false;
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    pub(crate) fn return_to_games(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tools.open() {
            self.tools.toggle(cx.reduce_motion());
        }
        self.notice = None;
        self.select_source(ALL.into(), w, cx);
        cx.notify();
    }

    pub(crate) fn searching(&self) -> bool {
        self.tools.open()
    }
    pub(crate) fn show_search(&mut self, cx: &mut Context<Self>) {
        if !self.tools.open() {
            self.tools.toggle(cx.reduce_motion());
            self.notice = None;
            cx.emit(Changed::Filter);
            cx.notify();
        }
    }

    pub(crate) fn receive_folder(
        &mut self,
        path: PathBuf,
        prism: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.busy || self.scan_id.is_some() {
            return false;
        }
        self.show_search(cx);
        self.start(GameSearchRequest::Folder { root: path.clone() }, cx);
        self.dropped_prism = prism.then_some(path);
        true
    }

    pub(crate) fn review_drop(
        &self,
        id: &str,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.searching()
            && self.scan.as_ref().is_some_and(|scan| scan.scan_id == id)
            && let Some(item) = self
                .candidates
                .iter()
                .map(|&i| &self.report.locations[i])
                .find(|x| x.root == path && x.layout == GameLayout::Prism)
        {
            self.review_prism(item, w, cx);
        }
    }

    fn start(&mut self, request: GameSearchRequest, cx: &mut Context<Self>) {
        self.dropped_prism = None;
        if self.scan_id.is_some() || self.busy {
            return;
        }
        use crate::resource_policy::Mode;
        let workers = match Mode::selected(cx) {
            Mode::Economy => 2,
            Mode::Balanced => 8,
            Mode::Performance => 12,
        };
        self.run(
            cx,
            move |service| service.start_game_search_with_limit(request, workers),
            |s, started, w, cx| {
                s.find.update(cx, |i, cx| i.set_value("", w, cx));
                s.follow(started.scan_id, cx);
            },
        );
    }

    fn follow(&mut self, id: String, cx: &mut Context<Self>) {
        if self.scan_id.as_ref() == Some(&id) {
            return;
        }
        self.scan_id = Some(id.clone());
        self.scan = None;
        self.change_scope = false;
        self.coverage_open = false;
        self.report = Default::default();
        self.matching.clear();
        self.location_filter = Default::default();
        self.candidate_scroll = Default::default();
        self.show_preview_pools = false;
        self.candidates.clear();
        let service = self.service.clone();
        let files = self.files.clone();
        let window = self.window;
        self.watching = Some(cx.spawn(async move |panel, cx| {
            let result = follow_scan(&service, &files, &id, &panel, window, cx).await;
            let _ = panel.update(cx, |s, cx| {
                if s.scan_id.as_ref() != Some(&id) {
                    return;
                }
                s.scan_id = None;
                let dropped=s.dropped_prism.take();
                if result.is_ok() && !s.cancelling
                    && let Some(path)=dropped
                    && s.scan.as_ref().is_some_and(|v|v.state==ylmcl_contract::VersionScanState::Completed)
                    && matches!(&s.report.request,Some(GameSearchRequest::Folder{root}) if root==&path){
                    cx.emit(Changed::DroppedPrism(id.clone(),path))
                }
                s.cancelling = false;
                s.watching = None;
                match result {
                    Ok(()) if s.report.request.is_none() => {
                        s.refresh(cx);
                        cx.emit(Changed::Registry);
                    }
                    Ok(()) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some(scan_id) = self.scan_id.clone() else {
            return;
        };
        if self.busy || self.cancelling {
            return;
        }
        self.cancelling = true;
        self.run(
            cx,
            move |service| service.cancel_version_scan(&CancelVersionScanRequest { scan_id }),
            |s, response, _, _| {
                // Acceptance is not terminal; keep showing "正在取消" until
                // the worker publishes its actual final state.
                if !response.cancelled {
                    s.cancelling = false;
                }
            },
        );
    }

    fn pick_root(&mut self, search: bool, cx: &mut Context<Self>) {
        #[cfg(all(windows, feature = "ui-replay"))]
        if search && let Some(folder) = cx.try_global::<SearchFixture>() {
            self.start(
                GameSearchRequest::Folder {
                    root: folder.0.clone(),
                },
                cx,
            );
            return;
        }
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if search {
                    "在这个文件夹里查找游戏"
                } else {
                    "选择含有 versions 的 Minecraft 游戏目录"
                }
                .into(),
            ),
        });
        cx.spawn(async move |panel, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = panel.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            if search {
                                s.start(GameSearchRequest::Folder { root: path }, cx)
                            } else {
                                s.add(path, None, cx)
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add(&mut self, path: PathBuf, scan: Option<String>, cx: &mut Context<Self>) {
        self.run(
            cx,
            move |service| match scan {
                Some(id) => service.accept_game_search_result(&id, path),
                None => service.add_version_root(AddVersionRootRequest { path }),
            },
            |s, snapshot, w, cx| {
                let id = snapshot.pool.pool_id.clone();
                let label = results::root_label(&snapshot.pool.root, &snapshot.pool.name);
                let total = snapshot.versions.len();
                let ready = snapshot
                    .versions
                    .iter()
                    .filter(|v| v.instance_id.is_some())
                    .count();
                s.selected = if snapshot.pool.kind == VersionPoolKind::Managed {
                    MANAGED.into()
                } else {
                    id.clone()
                };
                let current = s.snapshot.get_or_insert_with(empty_snapshot);
                current.pools.retain(|pool| pool.pool.pool_id != id);
                current.pools.push(snapshot);
                s.sync_source(w, cx);
                s.rebuild_candidates(cx);
                s.notice = Some(if ready == total {
                    format!(
                        "「{label}」中的 {total} 个版本已加入游戏库。游戏文件和存档仍在原目录。"
                    )
                } else {
                    format!(
                        "「{label}」中有 {ready} 个版本已加入游戏库，共 {total} 个。其余版本可查看原因。"
                    )
                });
                if s.tools.open() {
                    s.tools.toggle(cx.reduce_motion());
                }
                s.refresh(cx);
                cx.emit(Changed::Added);
            },
        );
    }

    fn exclusions_saved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ignored_candidates = self.scan.as_ref().map(|s| s.scan_id.clone());
        self.show_preview_pools = false;
        self.candidates.clear();
        self.matching.clear();
        self.report = Default::default();
        self.snapshot = None;
        self.selected = ALL.into();
        self.sync_source(w, cx);
        self.refresh(cx);
        cx.emit(Changed::Registry);
        cx.notify();
    }

    fn sync_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut choices = vec![
            Choice::new(ALL, "全部实例", ""),
            Choice::new(MANAGED, "YLMCL 管理版本", ""),
        ];
        let mut seen = HashSet::new();
        choices.extend(
            self.pools()
                .filter(|pool| pool.pool.kind == VersionPoolKind::Discovered)
                .filter(|pool| seen.insert(pool.pool.pool_id.as_str()))
                .map(|p| {
                    Choice::new(
                        &p.pool.pool_id,
                        results::root_label(&p.pool.root, &p.pool.name),
                        p.pool.root.display().to_string(),
                    )
                }),
        );
        if !choices.iter().any(|v| v.value == self.selected) {
            self.selected = ALL.into();
        }
        picker::sync(&self.source, choices, Some(&self.selected), w, cx);
        self.rebuild_members();
    }

    fn rebuild_members(&mut self) {
        self.members = self
            .active_pool()
            .into_iter()
            .flat_map(|p| &p.versions)
            .filter_map(|entry| entry.instance_id.clone())
            .collect();
    }

    pub(crate) fn source_id(&self) -> &str {
        &self.selected
    }

    pub(crate) fn select_source(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.selected, id);
        self.sync_source(w, cx);
        if self.selected != previous {
            cx.emit(Changed::Filter);
        }
        cx.notify();
    }

    fn pools(&self) -> impl Iterator<Item = &VersionPoolSnapshot> {
        self.snapshot.iter().flat_map(|p| &p.pools).chain(
            self.scan
                .iter()
                .filter(|_| self.show_preview_pools)
                .flat_map(|s| &s.pools),
        )
    }

    pub(super) fn active_pool(&self) -> Option<&VersionPoolSnapshot> {
        self.pools().find(|pool| pool.pool.pool_id == self.selected)
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = &ylmcl_contract::LocalVersionEntry> {
        self.pools().flat_map(|pool| &pool.versions)
    }

    pub(super) fn accepts(&self, row: &super::super::Row) -> bool {
        match self.selected.as_str() {
            ALL => true,
            MANAGED => row.instance.source.id != "local-version",
            _ => self.members.contains(&row.instance.id),
        }
    }

    fn rebuild_candidates(&mut self, cx: &mut Context<Self>) {
        let mut seen = self
            .pools()
            .map(|p| comparison_path(&p.pool.root))
            .collect::<HashSet<_>>();
        // A registry-only refresh can arrive before there is a native feed.
        if let Some(scan) = &self.scan
            && self.ignored_candidates.as_ref() != Some(&scan.scan_id)
        {
            if self.report.locations.is_empty() && self.report.request.is_none() {
                self.report
                    .locations
                    .extend(scan.candidates.iter().map(|root| GameLocation {
                        root: root.clone(),
                        layout: GameLayout::Versions,
                        name: None,
                        minecraft: None,
                        versions: 0,
                        review: false,
                    }));
            }
            let locations = &self.report.locations;
            // Keep visible rows under the pointer. Order only the new batch.
            self.candidates
                .retain(|&i| seen.insert(comparison_path(&locations[i].root)));
            let start = self.candidates.len();
            self.candidates.extend(
                locations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| seen.insert(comparison_path(&item.root)).then_some(i)),
            );
            self.candidates[start..].sort_by_cached_key(|&i| results::priority(&locations[i]));
        } else {
            self.candidates.clear();
        }
        self.narrow_results(cx, false);
    }
}

#[cfg(all(windows, feature = "ui-replay"))]
pub(crate) struct SearchFixture(pub PathBuf);
#[cfg(all(windows, feature = "ui-replay"))]
impl Global for SearchFixture {}

fn empty_snapshot() -> ListVersionPoolsResponse {
    ListVersionPoolsResponse {
        pools: vec![],
        excluded_roots: vec![],
        issues: vec![],
        active_scan: None,
    }
}

fn comparison_path(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.into_owned()
    }
}

async fn follow_scan(
    service: &Arc<AppService>,
    files: &FileWork,
    id: &str,
    panel: &WeakEntity<Discovery>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let mut changes = service.subscribe_version_scan(id).map_err(|e| e.message)?;
    let mut received = 0;
    loop {
        drop(changes.borrow_and_update());
        let service = service.clone();
        let key = id.to_owned();
        let snapshot = files
            .run(move || service.game_search_update(&key, received))
            .await?
            .map_err(|e| e.message)?;
        let status = snapshot.scan;
        let new_candidates = !snapshot.report.locations.is_empty();
        let next = received + snapshot.report.locations.len();
        let terminal = status.state.is_terminal();
        let new_pools = panel
            .update(cx, |s, cx| {
                let new_pools = status.pools.len() != s.scan.as_ref().map_or(0, |p| p.pools.len());
                if s.scan_id.as_deref() != Some(id) || s.report.locations.len() != received {
                    return Err("扫描任务已更换，请刷新版本库。".to_owned());
                }
                let mut report = snapshot.report;
                let mut locations = std::mem::take(&mut s.report.locations);
                locations.append(&mut report.locations);
                report.locations = locations;
                s.report = report;
                if new_pools {
                    s.show_preview_pools = true;
                }
                s.scan = Some(status);
                if new_pools || new_candidates {
                    s.rebuild_candidates(cx);
                }
                cx.notify();
                Ok(new_pools)
            })
            .map_err(|e| e.to_string())??;
        received = next;
        if new_pools {
            let _ = window.update(cx, |_, w, cx| {
                panel.update(cx, |s, cx| {
                    s.sync_source(w, cx);
                    if !terminal {
                        cx.emit(Changed::Registry);
                    }
                })
            });
        }
        if terminal {
            return Ok(());
        }
        changes
            .changed()
            .await
            .map_err(|_| "扫描任务已更换，请刷新版本库。".to_owned())?;
        // Progress and candidates can arrive in bursts. Read one
        // update for the burst; idle does not schedule reads or frames.
        cx.background_executor()
            .timer(Duration::from_millis(if received > 0 { 180 } else { 45 }))
            .await;
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
