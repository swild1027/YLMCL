mod exclusions;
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
    AddVersionRootRequest, CancelVersionScanRequest, ListVersionPoolsResponse,
    StartVersionScanRequest, VersionPoolKind, VersionPoolSnapshot, VersionScanStatus,
};

const ALL: &str = "all";
const MANAGED: &str = "managed";

/// A double-click preview must not automatically discover existing game data.
pub(crate) struct IsolatedPreview;
impl Global for IsolatedPreview {}

pub(crate) enum Changed {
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
    candidates: Vec<PathBuf>,
    candidate_scroll: UniformListScrollHandle,
    tools: crate::disclosure::Disclosure,
    issues: crate::disclosure::Disclosure,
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
            candidates: Vec::new(),
            candidate_scroll: Default::default(),
            tools: Default::default(),
            issues: Default::default(),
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
                    let started = service.start_version_scan(StartVersionScanRequest::default())?;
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
                            s.rebuild_candidates();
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

    fn start(&mut self, deep: bool, cx: &mut Context<Self>) {
        if self.scan_id.is_some() {
            return;
        }
        self.run(
            cx,
            move |service| {
                service.start_version_scan(StartVersionScanRequest {
                    include_fixed_volumes: deep,
                })
            },
            |s, started, _, cx| s.follow(started.scan_id, cx),
        );
    }

    fn follow(&mut self, id: String, cx: &mut Context<Self>) {
        if self.scan_id.as_ref() == Some(&id) {
            return;
        }
        self.scan_id = Some(id.clone());
        self.scan = None;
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
                s.cancelling = false;
                s.watching = None;
                match result {
                    Ok(()) => {
                        s.refresh(cx);
                        cx.emit(Changed::Registry);
                    }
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

    fn pick_root(&mut self, cx: &mut Context<Self>) {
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
            prompt: Some("选择 Minecraft 游戏目录".into()),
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
                            s.add(path, cx);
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

    fn add(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.run(
            cx,
            move |service| service.add_version_root(AddVersionRootRequest { path }),
            |s, snapshot, w, cx| {
                let id = snapshot.pool.pool_id.clone();
                let label = snapshot.pool.name.clone();
                s.selected = if snapshot.pool.kind == VersionPoolKind::Managed {
                    MANAGED.into()
                } else {
                    id.clone()
                };
                let current = s.snapshot.get_or_insert_with(empty_snapshot);
                current.pools.retain(|pool| pool.pool.pool_id != id);
                current.pools.push(snapshot);
                s.sync_source(w, cx);
                s.rebuild_candidates();
                s.notice = Some(format!("已载入「{label}」。"));
                s.refresh(cx);
                cx.emit(Changed::Added);
            },
        );
    }

    fn exclusions_saved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ignored_candidates = self.scan.as_ref().map(|s| s.scan_id.clone());
        self.show_preview_pools = false;
        self.candidates.clear();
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
                        &p.pool.name,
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

    fn rebuild_candidates(&mut self) {
        let committed = self
            .pools()
            .map(|p| comparison_path(&p.pool.root))
            .collect::<HashSet<_>>();
        let mut seen = HashSet::new();
        self.candidates = self
            .scan
            .iter()
            .filter(|s| self.ignored_candidates.as_ref() != Some(&s.scan_id))
            .flat_map(|s| &s.candidates)
            .filter(|path| {
                let key = comparison_path(path);
                !committed.contains(&key) && seen.insert(key)
            })
            .cloned()
            .collect();
    }
}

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
    loop {
        drop(changes.borrow_and_update());
        let service = service.clone();
        let key = id.to_owned();
        let status = files
            .run(move || service.version_scan_status(&key))
            .await?
            .map_err(|e| e.message)?;
        let terminal = status.state.is_terminal();
        let new_pools = panel
            .update(cx, |s, cx| {
                let new_pools = status.pools.len() != s.scan.as_ref().map_or(0, |p| p.pools.len());
                let new_candidates =
                    status.candidates.len() != s.scan.as_ref().map_or(0, |p| p.candidates.len());
                if new_pools {
                    s.show_preview_pools = true;
                }
                s.scan = Some(status);
                if new_pools || new_candidates {
                    s.rebuild_candidates();
                }
                cx.notify();
                new_pools
            })
            .map_err(|e| e.to_string())?;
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
        // Progress and candidates can arrive in bursts. Read one full
        // snapshot for the burst; idle does not schedule reads or frames.
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
