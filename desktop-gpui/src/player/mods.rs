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
use ylmcl_app::{AppService, ModReview};
use ylmcl_contract::{
    CheckModUpdatesRequest, CheckModUpdatesResponse, DownloadRecipe, DownloadTaskSnapshot,
    DownloadTaskState, ListLocalModsResponse, LocalModRow, ModUpdateApplyRequest,
    ModUpdateApplyResponse, ModUpdateRow, ModUpdateState, RemoveLocalModRequest,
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
    review: Arc<ModReview>,
    shared: bool,
    updates_allowed: Result<bool, String>,
}
fn inventory(svc: &AppService, id: &str) -> Result<Inventory, String> {
    let (observed, review) = svc.review_mod_inventory(id).map_err(|e| e.message)?;
    Ok(Inventory {
        listing: observed.listing,
        review: Arc::new(review),
        shared: observed.shared,
        updates_allowed: observed.updates_allowed.map_err(|e| e.message),
    })
}
type Rows = Vec<(String, String)>;

struct Power {
    rows: Rows,
    enabled: bool,
    impact: Vec<ylmcl_app::ModImpact>,
}

impl Power {
    fn new(rows: Rows, enabled: bool) -> Self {
        Self {
            rows,
            enabled,
            impact: Vec::new(),
        }
    }
}

enum Change {
    Power(Power),
    Import(PathBuf),
    Remove {
        row_id: String,
        name: String,
        confirmation: String,
    },
}

#[derive(Default)]
struct Feedback {
    undo: Option<(Box<ModReview>, bool)>,
    failed: Vec<ylmcl_contract::VersionPoolIssue>,
}

enum ResultView {
    Confirm(Power),
    Finished(Result<String, String>, Feedback),
}

fn with_dependency_warnings(
    mut message: String,
    warnings: impl IntoIterator<Item = String>,
) -> String {
    let unique: std::collections::BTreeSet<_> = warnings.into_iter().collect();
    if let Some(first) = unique.first() {
        message.push('\n');
        message.push_str(first);
        if unique.len() > 1 {
            message.push_str(&format!(" 另有 {} 项依赖需要核对。", unique.len() - 1));
        }
    }
    message
}

fn modify(
    s: &AppService,
    id: &str,
    review: &ModReview,
    change: Change,
) -> Result<ResultView, String> {
    use ylmcl_app::ModToggleDecision;
    let mut feedback = Feedback::default();
    let message = match change {
        Change::Power(mut action) => {
            let ids: Vec<_> = action.rows.iter().map(|(id, _)| id.clone()).collect();
            let enabled = action.enabled;
            let report = match s
                .toggle_reviewed_mods(review, &ids, enabled, Some(&action.impact))
                .map_err(|e| e.message)?
            {
                ModToggleDecision::Confirm(impact) => {
                    action.impact = impact;
                    return Ok(ResultView::Confirm(action));
                }
                ModToggleDecision::Applied(report, undo) => {
                    feedback.undo = undo.map(|snapshot| (snapshot, !enabled));
                    report
                }
            };
            let names: HashMap<_, _> = action.rows.into_iter().collect();
            let mut warnings = Vec::new();
            let mut succeeded = 0;
            for outcome in report.outcomes {
                match outcome.result {
                    Ok(notes) => {
                        succeeded += 1;
                        warnings.extend(notes);
                    }
                    Err(e) => feedback.failed.push(ylmcl_contract::VersionPoolIssue {
                        path: names.get(&outcome.row_id).unwrap_or(&outcome.row_id).into(),
                        message: e.message,
                    }),
                }
            }
            let label = if enabled { "启用" } else { "停用" };
            let count = feedback.failed.len();
            let mut text = match (succeeded, count) {
                (0, _) => format!("{count} 个模组未能{label}。"),
                (_, 0) => format!("已{label} {succeeded} 个模组。"),
                _ => format!("已{label} {succeeded} 项，{count} 项未完成。"),
            };
            if let Some(error) = report.intent_error {
                text.push_str(&format!(
                    "\n整合包未能记录这次更改，请先核对文件。{}",
                    error.message
                ));
                Err(text)
            } else if let Some(first) = feedback.failed.first() {
                text.push_str(&format!("\n{}　{}", first.path.display(), first.message));
                Err(with_dependency_warnings(text, warnings))
            } else {
                Ok(with_dependency_warnings(text, warnings))
            }
        }
        Change::Import(path) => s
            .install_reviewed_local_mod(review, path, None)
            .map(|row| format!("已添加 {}。", row.file_name))
            .map_err(|e| e.message),
        Change::Remove {
            row_id,
            name,
            confirmation,
        } => s
            .remove_local_mod(RemoveLocalModRequest {
                instance_id: id.into(),
                row_id,
                confirmation,
            })
            .map(|r| with_dependency_warnings(format!("已删除 {name}。"), r.dependency_warnings))
            .map_err(|e| e.message),
    };
    Ok(ResultView::Finished(message, feedback))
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
    // Checked, visible rows by current state. Only list/filter/selection
    // changes invalidate these counts, never hover or artwork delivery.
    selected_counts: [usize; 2],
    filter: Filter,
    scope: u64,
    scroll: UniformListScrollHandle,
    busy: bool,
    confirm: Option<Power>,
    feedback: Feedback,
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
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索模组、文件名或 ID"));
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
            selected_counts: [0; 2],
            filter: Filter::All,
            scope: 0,
            scroll: UniformListScrollHandle::new(),
            busy: false,
            confirm: None,
            feedback: Feedback::default(),
            last_task: None,
            notice: None,
            error: None,
        };
        s.reload(cx);
        s
    }
    pub(super) fn blocked(&self) -> bool {
        self.busy || self.confirm.is_some()
    }
    fn writable(&self) -> bool {
        self.listing
            .as_ref()
            .is_some_and(|s| !s.shared && s.updates_allowed.is_ok())
    }
    fn review(&self) -> Arc<ModReview> {
        self.listing
            .as_ref()
            .expect("displayed inventory")
            .review
            .clone()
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
        self.notice = None;
        self.feedback = Feedback::default();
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
                if self.feedback.undo.as_ref().is_some_and(|(review, _)| {
                    review
                        .row_ids()
                        .any(|id| !review.same_row(&next.review, id))
                }) {
                    self.feedback.undo = None;
                    self.error = Some(
                        "更改后文件又有变化，已刷新列表。请核对当前状态，无法直接撤销。".into(),
                    );
                    self.notice = None;
                }
                let count = self.selected.len();
                self.selected.retain(|id| {
                    self.listing
                        .as_ref()
                        .is_some_and(|old| old.review.same_row(&next.review, id))
                });
                if self.notice.is_none() && self.error.is_none() && self.selected.len() != count {
                    self.notice = Some(format!(
                        "{} 项已变化或移出列表，已取消勾选。",
                        count - self.selected.len()
                    ));
                }
                self.listing = Some(next);
            }
            Err(e) => {
                self.listing = None;
                self.feedback.undo = None;
                self.selected.clear();
                self.error = Some(match self.error.take().or(self.notice.take()) {
                    Some(old) => format!("{old}\n列表未能刷新，请重试。{e}"),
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
        self.selected_counts = [0; 2];
        if reset_scroll {
            self.scope += 1;
            if self.confirm.take().is_some() {
                self.notice = Some("筛选已改变，刚才的停用操作已取消。".into());
            }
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
        self.count_selected();
    }
    fn visible_snapshot(&self) -> impl Iterator<Item = &LocalModRow> {
        self.visible_rows
            .iter()
            .filter_map(|&i| self.listing.as_ref()?.listing.rows.get(i))
    }
    fn count_selected(&mut self) {
        if self.selected.is_empty() {
            self.selected_counts = [0; 2];
            return;
        }
        self.selected_counts = self.visible_snapshot().fold([0; 2], |mut counts, row| {
            if self.selected.contains(&row.row_id) {
                counts[usize::from(row.enabled)] += 1;
            }
            counts
        });
    }
    fn change(&mut self, what: Change, cx: &mut Context<Self>) {
        if self.blocked() || !self.writable() {
            return;
        }
        self.busy = true;
        self.dispatch_change(what, cx);
    }
    fn undo(&mut self, cx: &mut Context<Self>) {
        let (Some(list), Some((review, enabled))) = (&self.listing, &self.feedback.undo) else {
            return;
        };
        let rows = list
            .listing
            .rows
            .iter()
            .filter(|r| review.same_row(&list.review, &r.row_id))
            .map(|r| (r.row_id.clone(), r.file_name.clone()))
            .collect::<Vec<_>>();
        if rows.len() == review.row_ids().count() {
            self.change(Change::Power(Power::new(rows, *enabled)), cx);
        }
    }
    fn dispatch_change(&mut self, what: Change, cx: &mut Context<Self>) {
        self.notice = None;
        self.error = None;
        let svc = self.service.clone();
        let id = self.id.clone();
        let review = self.review();
        let scope = self.scope;
        let task = self.files.run(move || {
            let changed = modify(&svc, &id, &review, what)
                .unwrap_or_else(|error| ResultView::Finished(Err(error), Feedback::default()));
            let latest = matches!(changed, ResultView::Finished(..)).then(|| inventory(&svc, &id));
            (changed, latest)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((ResultView::Confirm(action), _)) if s.scope == scope => {
                        s.confirm = Some(action)
                    }
                    Ok((ResultView::Confirm(_), _)) => {
                        s.notice = Some("筛选已改变，刚才的停用操作已取消。".into());
                    }
                    Ok((ResultView::Finished(change, feedback), latest)) => {
                        s.feedback = feedback;
                        match change {
                            Ok(note) => s.notice = Some(note),
                            Err(e) => s.error = Some(e),
                        }
                        s.accept(latest.expect("reread after a change"), cx);
                    }
                    Err(e) => s.accept(Err(e), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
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
            prompt: Some("选择要添加的模组文件（.jar）".into()),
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
        let Some(inventory) = &self.listing else {
            return;
        };
        let review = inventory.review.clone();
        let svc = self.service.clone();
        let folder = row_id.is_none();
        let task = self.files.run(move || {
            svc.reviewed_mod_location(&review, row_id.as_deref())
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| match r {
                Ok(path) if folder => cx.open_with_system(&path),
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
        self.feedback.failed.clear();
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
        review: Arc<ModReview>,
        cx: &mut Context<Self>,
    ) {
        if self.blocked()
            || !self.writable()
            || !self.updates_allowed()
            || request.instance_id != self.id
            || !Arc::ptr_eq(&review, &self.review())
        {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        self.feedback = Feedback::default();
        let svc = self.service.clone();
        let expected = request.clone();
        let task = self.files.run(move || {
            svc.reviewed_mod_location(&review, Some(&request.row_id))
                .map_err(|e| e.message)?;
            svc.start_download(DownloadRecipe::ModUpdate(request))
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = match task.await.and_then(|r| r) {
                Ok(started) => {
                    let Ok(wait) = view.update(cx, |s, cx| {
                        s.last_task = Some(started.task_id.clone());
                        s.notice = Some("更新已提交，可在下载任务里查看进度。".into());
                        cx.notify();
                        let svc = s.service.clone();
                        s.runtime.spawn(async move {
                            let item = svc
                                .wait_download_attempt(
                                    &started.task_id,
                                    Some(&started.execution_id),
                                )
                                .await
                                .map_err(|e| e.message)?;
                            update_result(item, &expected)
                        })
                    }) else {
                        return;
                    };
                    wait.await.map_err(|e| e.to_string()).and_then(|r| r)
                }
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.reload(cx);
                match result {
                    Ok(note) => s.notice = Some(note),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn update_result(
    item: DownloadTaskSnapshot,
    request: &ModUpdateApplyRequest,
) -> Result<String, String> {
    match item.state {
        DownloadTaskState::Cancelled => return Ok("已取消更新。".into()),
        DownloadTaskState::RequiresResume => return Ok("更新已中断，可在下载任务中继续。".into()),
        DownloadTaskState::Failed => return Err("更新失败，请在下载任务中查看原因。".into()),
        DownloadTaskState::Succeeded => {}
        _ => return Err("未能确认更新结果，请查看下载任务。".into()),
    }
    let response = item
        .result
        .and_then(|v| serde_json::from_value::<ModUpdateApplyResponse>(v).ok())
        .filter(|r| {
            r.instance_id == request.instance_id
                && r.row.row_id == request.row_id
                && r.row.managed
                && r.row.source_id.as_ref() == Some(&request.source_id)
                && r.row.project_id.as_ref() == Some(&request.project_id)
                && r.row.version_id.as_ref() == Some(&request.version_id)
                && r.row.file_id.as_ref() == Some(&request.file_id)
                && r.row
                    .sha1
                    .as_ref()
                    .is_some_and(|v| v.eq_ignore_ascii_case(&request.expected_sha1))
        })
        .ok_or("未能核对更新后的模组，请先检查本地版本。")?;
    if item.persistence_error.is_some() {
        return Err("模组已更新，但任务记录未能保存。请先核对本地版本。".into());
    }
    Ok(with_dependency_warnings(
        format!("已更新「{}」。", response.row.metadata.name),
        response.row.dependency_warnings,
    ))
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
