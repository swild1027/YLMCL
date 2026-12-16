use crate::{catalog_art::Gallery, file_work::FileWork};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    CheckModUpdatesRequest, CheckModUpdatesResponse, DownloadRecipe, DownloadTaskSnapshot,
    DownloadTaskState, GetVersionSettingsRequest, InstallLocalModRequest, ListLocalModsRequest,
    ListLocalModsResponse, LocalModRow, ModUpdateApplyRequest, ModUpdateApplyResponse,
    ModUpdateRow, ModUpdateState, RemoveLocalModRequest,
};

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
mod view;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Enabled,
    Disabled,
    Updates,
}
impl Filter {
    fn id(self) -> &'static str {
        match self {
            Self::All => "mods-all",
            Self::Enabled => "mods-enabled",
            Self::Disabled => "mods-disabled",
            Self::Updates => "mods-updates",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Enabled => "已启用",
            Self::Disabled => "已停用",
            Self::Updates => "可更新",
        }
    }
    fn accepts(self, row: &LocalModRow, update: Option<&ModUpdateRow>) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => row.enabled,
            Self::Disabled => !row.enabled,
            Self::Updates => update.is_some_and(|r| r.state == ModUpdateState::UpdateAvailable),
        }
    }
}
const FILTERS: [Filter; 4] = [
    Filter::All,
    Filter::Enabled,
    Filter::Disabled,
    Filter::Updates,
];

struct Inventory {
    listing: ListLocalModsResponse,
    shared: bool,
    updates_allowed: Result<bool, String>,
}
fn inventory(svc: &AppService, id: &str) -> Result<Inventory, String> {
    let dirs = svc.instance_directories(id).map_err(|e| e.message)?;
    let listing = svc
        .list_local_mods(ListLocalModsRequest {
            instance_id: id.into(),
        })
        .map_err(|e| e.message)?;
    if listing.mods_dir != dirs.writable_dir.join("mods") {
        return Err("读取期间实例目录布局已变化，请刷新 Mod 列表。".into());
    }
    let updates_allowed = svc
        .version_settings(&GetVersionSettingsRequest {
            instance_id: id.into(),
        })
        .map(|r| r.settings.disable_mod_updates != Some(true))
        .map_err(|e| e.message);
    Ok(Inventory {
        listing,
        shared: dirs.shared_writable_dir,
        updates_allowed,
    })
}

enum Change {
    Power(Vec<(String, String)>, bool),
    Import(PathBuf),
    Remove {
        row_id: String,
        name: String,
        confirmation: String,
    },
}

fn same_observed_file(row: &LocalModRow, expected: &LocalModRow) -> bool {
    row.row_id == expected.row_id
        && row.disk_path == expected.disk_path
        && row.size_bytes == expected.size_bytes
        && row.receipt_id == expected.receipt_id
        && row.file_id == expected.file_id
        && row.sha1 == expected.sha1
}

fn has_observed_file(svc: &AppService, id: &str, expected: &LocalModRow) -> Result<bool, String> {
    let listed = svc
        .list_local_mods(ListLocalModsRequest {
            instance_id: id.into(),
        })
        .map_err(|e| e.message)?;
    Ok(listed
        .rows
        .iter()
        .any(|row| same_observed_file(row, expected)))
}

fn with_dependency_warnings(message: String, warnings: impl IntoIterator<Item = String>) -> String {
    let unique: std::collections::BTreeSet<_> = warnings.into_iter().collect();
    if unique.is_empty() {
        return message;
    }
    let total = unique.len();
    let details = unique.into_iter().take(3).collect::<Vec<_>>().join(
        "
",
    );
    let more = if total > 3 {
        format!(
            "
另有 {} 项依赖待核验。",
            total - 3
        )
    } else {
        String::new()
    };
    format!(
        "{message}
依赖待核验：
{details}{more}"
    )
}

fn modify(
    s: &AppService,
    id: &str,
    location: &std::path::Path,
    change: Change,
) -> Result<String, String> {
    if !matches!(&change, Change::Power(..)) {
        let resolved = s.instance_directories(id).map_err(|e| e.message)?;
        if resolved.shared_writable_dir || resolved.writable_dir.join("mods") != location {
            return Err("此实例的 Mod 目录已变化或当前为共享目录，未写入。请刷新核对。".into());
        }
    }
    match change {
        Change::Power(rows, enabled) => {
            let ids: Vec<_> = rows.iter().map(|(row, _name)| row.clone()).collect();
            let names: std::collections::HashMap<_, _> = rows.into_iter().collect();
            let report = s
                .set_local_mods_enabled(id, Some(location), &ids, enabled)
                .map_err(|problem| problem.message)?;
            let mut failed = Vec::new();
            let mut succeeded = 0;
            let mut warnings = Vec::new();
            for outcome in report.outcomes {
                match outcome.result {
                    Ok(notes) => {
                        succeeded += 1;
                        warnings.extend(notes);
                    }
                    Err(problem) => {
                        let name = names.get(&outcome.row_id).unwrap_or(&outcome.row_id);
                        failed.push(format!("{name}：{}", problem.message));
                    }
                }
            }
            let label = if enabled { "启用" } else { "停用" };
            if let Some(error) = report.intent_error {
                let details = failed
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(with_dependency_warnings(
                    format!(
                        "已确认{label} {succeeded} 项，{} 项未完成；意图记录尚未结算：{}\n{details}",
                        failed.len(),
                        error.message
                    ),
                    warnings,
                ));
            }
            if failed.is_empty() {
                Ok(with_dependency_warnings(
                    format!("{succeeded} 个 Mod 已处于{label}状态。"),
                    warnings,
                ))
            } else {
                let total = failed.len();
                let first = failed.into_iter().take(3).collect::<Vec<_>>().join("\n");
                let summary = if succeeded == 0 {
                    format!("未能{label}所选的 {total} 项。")
                } else {
                    format!("已确认{label} {succeeded} 项，{total} 项未完成。")
                };
                Err(with_dependency_warnings(
                    format!("{summary}\n{first}"),
                    warnings,
                ))
            }
        }
        Change::Import(path) => {
            let row = s
                .install_local_mod(InstallLocalModRequest {
                    instance_id: id.into(),
                    path,
                    overwrite: false,
                })
                .map_err(|e| e.message)?;
            Ok(format!("已安装 {}。", row.file_name))
        }
        Change::Remove {
            row_id,
            name,
            confirmation,
        } => {
            let result = s
                .remove_local_mod(RemoveLocalModRequest {
                    instance_id: id.into(),
                    row_id,
                    confirmation,
                })
                .map_err(|e| e.message)?;
            Ok(with_dependency_warnings(
                format!("已删除 {name}。"),
                result.dependency_warnings,
            ))
        }
    }
}

fn active(state: DownloadTaskState) -> bool {
    matches!(
        state,
        DownloadTaskState::Running | DownloadTaskState::Paused | DownloadTaskState::Cancelling
    )
}

pub(super) enum Navigate {
    Browse(String),
    Tasks(String),
}
impl EventEmitter<Navigate> for ModDesk {}

pub(super) struct ModDesk {
    id: String,
    data: PathBuf,
    service: Arc<AppService>,
    runtime: Handle,
    files: FileWork,
    art: Entity<Gallery>,
    _art: Subscription,
    query: Entity<InputState>,
    _query: Subscription,
    listing: Option<Inventory>,
    updates: Option<HashMap<String, ModUpdateRow>>,
    visible_rows: Vec<usize>,
    filtered_counts: [usize; 4],
    selected: HashSet<String>,
    filter: Filter,
    scroll: UniformListScrollHandle,
    busy: bool,
    pending: Option<DownloadTaskSnapshot>,
    dropped: Option<PathBuf>,
    last_task: Option<String>,
    notice: Option<String>,
    error: Option<String>,
}

impl ModDesk {
    pub(super) fn new(
        id: String,
        data: PathBuf,
        service: Arc<AppService>,
        runtime: Handle,
        files: FileWork,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let art = crate::catalog_art::shared(runtime.clone(), cx);
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder("搜索名称、文件、描述或 Mod ID"));
        let _query = cx.subscribe(&query, |s: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                s.index(true, cx);
                cx.notify();
            }
        });
        let _art = cx.observe(&art, |_: &mut Self, _, cx| cx.notify());
        let mut s = Self {
            id,
            data,
            service,
            runtime,
            files,
            art,
            _art,
            query,
            _query,
            listing: None,
            updates: None,
            visible_rows: Vec::new(),
            filtered_counts: [0; 4],
            selected: HashSet::new(),
            filter: Filter::All,
            scroll: UniformListScrollHandle::new(),
            busy: false,
            pending: None,
            dropped: None,
            last_task: None,
            notice: None,
            error: None,
        };
        s.reload(cx);
        s
    }
    fn blocked(&self) -> bool {
        self.busy || self.pending.as_ref().is_some_and(|p| active(p.state))
    }
    fn writable(&self) -> bool {
        self.listing.as_ref().is_some_and(|s| !s.shared)
    }
    fn updates_allowed(&self) -> bool {
        self.listing
            .as_ref()
            .is_some_and(|s| matches!(s.updates_allowed, Ok(true)))
    }
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        if self.blocked() {
            return;
        }
        self.busy = true;
        self.error = None;
        let svc = self.service.clone();
        let id = self.id.clone();
        let task = self.files.run(move || inventory(&svc, &id));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.accept(result, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn accept(&mut self, result: Result<Inventory, String>, cx: &mut Context<Self>) {
        self.updates = None;
        if self.filter == Filter::Updates {
            self.filter = Filter::All;
        }
        match result {
            Ok(next) => {
                let ids: HashSet<_> = next.listing.rows.iter().map(|row| &row.row_id).collect();
                self.selected.retain(|id| ids.contains(id));
                self.listing = Some(next);
            }
            Err(e) => {
                self.listing = None;
                self.selected.clear();
                self.error = Some(match self.error.take() {
                    Some(old) => format!("{old}\n重新读取：{e}"),
                    None => e,
                });
            }
        }
        self.index(false, cx);
    }
    fn index(&mut self, reset_scroll: bool, cx: &App) {
        let text = self.query.read(cx).value();
        let q = text.trim().to_lowercase();
        self.visible_rows.clear();
        self.filtered_counts = [0; 4];
        if reset_scroll {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        let Some(inventory) = &self.listing else {
            return;
        };
        for (ix, row) in inventory.listing.rows.iter().enumerate() {
            let m = &row.metadata;
            if !q.is_empty()
                && ![
                    m.name.as_str(),
                    row.file_name.as_str(),
                    m.description.as_deref().unwrap_or(""),
                ]
                .into_iter()
                .chain(m.mod_ids.iter().map(String::as_str))
                .chain(m.contained_mods.iter().map(String::as_str))
                .any(|value| value.to_lowercase().contains(&q))
            {
                continue;
            }
            let update = self
                .updates
                .as_ref()
                .and_then(|states| states.get(&row.row_id));
            for (i, filter) in FILTERS.into_iter().enumerate() {
                if filter.accepts(row, update) {
                    self.filtered_counts[i] += 1;
                    if self.filter == filter {
                        self.visible_rows.push(ix);
                    }
                }
            }
        }
    }
    fn visible_snapshot(&self) -> impl Iterator<Item = &LocalModRow> {
        self.visible_rows
            .iter()
            .filter_map(|&i| self.listing.as_ref()?.listing.rows.get(i))
    }
    fn change(&mut self, what: Change, cx: &mut Context<Self>) {
        if self.blocked() || !self.writable() {
            return;
        }
        self.busy = true;
        self.dispatch_change(what, cx);
    }
    fn dispatch_change(&mut self, what: Change, cx: &mut Context<Self>) {
        self.notice = None;
        self.error = None;
        let svc = self.service.clone();
        let id = self.id.clone();
        let location = self
            .listing
            .as_ref()
            .expect("checked writable")
            .listing
            .mods_dir
            .clone();
        let task = self.files.run(move || {
            let changed = modify(&svc, &id, &location, what);
            let latest = inventory(&svc, &id);
            (changed, latest)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((change, latest)) => {
                        match change {
                            Ok(note) => s.notice = Some(note),
                            Err(e) => s.error = Some(e),
                        }
                        s.accept(latest, cx);
                    }
                    Err(e) => s.accept(Err(e), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn review_drop(&mut self,path:PathBuf,cx:&mut Context<Self>){
        self.dropped=Some(path);
        cx.notify()
    }
    fn choose_jar(&mut self, cx: &mut Context<Self>) {
        if self.blocked() || !self.writable() {
            return;
        }
        self.busy = true;
        let file = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择一份 .jar Mod 文件".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = file
                .await
                .map_err(|_| "文件选择器已关闭。".to_owned())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                match result {
                    Ok(Some(paths)) if !paths.is_empty() && s.writable() => {
                        s.dispatch_change(Change::Import(paths.into_iter().next().unwrap()), cx);
                        return;
                    }
                    Err(e) => s.error = Some(e),
                    _ => {}
                }
                s.busy = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn folder(&mut self, row_id: Option<String>, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let svc = self.service.clone();
        let task = self.files.run(move || {
            let path = match row_id {
                Some(row_id) => svc
                    .list_local_mods(ListLocalModsRequest { instance_id: id })
                    .map_err(|e| e.message)?
                    .rows
                    .into_iter()
                    .find(|r| r.row_id == row_id)
                    .map(|r| r.disk_path)
                    .ok_or_else(|| "这份 Mod 已不在当前列表，请刷新。".to_owned())?,
                None => svc
                    .instance_directories(&id)
                    .map_err(|e| e.message)?
                    .writable_dir
                    .join("mods"),
            };
            if path.exists() {
                Ok(path)
            } else {
                Err("文件或目录不存在，请刷新列表。".to_owned())
            }
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| match r {
                Ok(path) if path.is_dir() => cx.open_with_system(&path),
                Ok(path) => cx.reveal_path(&path),
                Err(e) => {
                    s.error = Some(e);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.blocked() || !self.updates_allowed() {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        let svc = self.service.clone();
        let id = self.id.clone();
        let task = self.runtime.spawn(async move {
            svc.check_local_mod_updates(CheckModUpdatesRequest { instance_id: id })
                .await
        });
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(check) => s.accept_updates(check, cx),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn accept_updates(&mut self, check: CheckModUpdatesResponse, cx: &App) {
        let available = check
            .rows
            .iter()
            .filter(|r| r.state == ModUpdateState::UpdateAvailable)
            .count();
        let failures = check
            .rows
            .iter()
            .filter(|r| r.state == ModUpdateState::CheckFailed)
            .count();
        self.notice = Some(format!(
            "{} 个兼容候选 · {} 项来源未确认 · {} 项检查失败",
            available, check.unverified_rows, failures
        ));
        self.updates = Some(
            check
                .rows
                .into_iter()
                .map(|r| (r.row_id.clone(), r))
                .collect(),
        );
        self.index(false, cx);
    }
    fn apply_update(
        &mut self,
        request: ModUpdateApplyRequest,
        expected: LocalModRow,
        cx: &mut Context<Self>,
    ) {
        if self.blocked()
            || !self.writable()
            || !self.updates_allowed()
            || request.instance_id != self.id
        {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        let svc = self.service.clone();
        let task = self.files.run(move || {
            if !has_observed_file(&svc, &request.instance_id, &expected)? {
                return Err("已安装的 Mod 在确认前已变化。重新检查后再更新。".into());
            }
            svc.start_download(DownloadRecipe::ModUpdate(request))
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(snapshot) => {
                        s.last_task = Some(snapshot.task_id.clone());
                        s.notice = Some("已提交更新任务，可在下载任务里查看或控制。".into());
                        s.follow_update(snapshot, cx);
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn follow_update(&mut self, snapshot: DownloadTaskSnapshot, cx: &mut Context<Self>) {
        if !active(snapshot.state) {
            self.finish_update(Ok(snapshot), cx);
            return;
        }
        let svc = self.service.clone();
        let id = snapshot.task_id.clone();
        self.pending = Some(snapshot);
        let task = self
            .runtime
            .spawn(async move { svc.wait_download(&id).await });
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| s.finish_update(r, cx));
        })
        .detach();
    }
    fn finish_update(&mut self, r: Result<DownloadTaskSnapshot, String>, cx: &mut Context<Self>) {
        self.pending = None;
        match r {
            Ok(item) if item.state == DownloadTaskState::Succeeded => {
                self.reload(cx);
                let warnings = item
                    .result
                    .and_then(|v| serde_json::from_value::<ModUpdateApplyResponse>(v).ok())
                    .map(|v| v.row.dependency_warnings)
                    .unwrap_or_default();
                self.notice = Some(with_dependency_warnings(
                    "Mod 更新已完成。".into(),
                    warnings,
                ));
            }
            Ok(item) => {
                self.notice = Some(format!(
                    "更新任务：{}。",
                    match item.state {
                        DownloadTaskState::Failed => "未完成，请在任务记录查看原因",
                        DownloadTaskState::Cancelled => "已取消",
                        DownloadTaskState::RequiresResume => "需要在任务记录继续",
                        _ => "请在任务记录查看",
                    }
                ))
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
}

fn update_request(
    id: &str,
    row: &LocalModRow,
    update: &ModUpdateRow,
) -> Option<ModUpdateApplyRequest> {
    let candidate = update.candidate.as_ref()?;
    let checksum = candidate.checksum.as_ref()?;
    if !row.managed
        || update.state != ModUpdateState::UpdateAvailable
        || row.row_id != update.row_id
        || row.source_id != update.source_id
        || row.project_id != update.project_id
        || row.file_id.is_none()
        || row.file_id != update.current_file_id
        || checksum.algorithm != "sha1"
    {
        return None;
    }
    let request = ModUpdateApplyRequest {
        confirmed_from: Some((row.file_id.clone()?, row.sha1.clone()?)),
        instance_id: id.into(),
        row_id: row.row_id.clone(),
        source_id: update.source_id.clone()?,
        project_id: update.project_id.clone()?,
        version_id: candidate.version_id.clone(),
        file_id: candidate.file_id.clone(),
        expected_sha1: checksum.value.clone(),
        file_name: candidate.file_name.clone(),
    };
    request.validate().ok()?;
    Some(request)
}
