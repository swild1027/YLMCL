//! Player-owned backups. A game and its saved worlds are an optional entry
//! point. Losing that game must not prevent extracting a backup.
mod external;
mod lifecycle;
mod tasks;
mod view;

use crate::{
    Desktop, Event,
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
    settings::muted,
    transfers::bytes,
    ui,
};
use gpui_kit::{
    assets::IconName as Glyph,
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use history::external::lifecycle::{Cycle, Review};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::{
    AppService,
    history::{self, Catalog, Point, Scope, Store},
    saves::{Published, RecoveryTarget, World},
    storage_center::{HistoryPlace, HistoryPlaces},
};
use ylmcl_contract::InstanceSummary;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    Backup,
    Recover,
}

#[derive(Clone)]
pub(crate) struct WorldContext {
    pub game: InstanceSummary,
    pub source: Option<World>,
    pub icon: Option<Arc<RenderImage>>,
    pub landmark: usize,
    pub shared: bool,
    pub intent: Intent,
}
impl WorldContext {
    fn title(&self) -> Option<&str> {
        self.source.as_ref().map(|v| {
            v.level
                .as_ref()
                .ok()
                .map(|level| level.name.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(&v.folder)
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Create,
    Open,
    Save,
    Continue,
    Check,
    Extract,
    Export,
    Restore,
    Play,
}
impl Action {
    // Existing automation IDs remain stable across label and route changes.
    fn id(self) -> &'static str {
        match self {
            Self::Create => "新建仓库…",
            Self::Open => "打开已有仓库…",
            Self::Save => "新建独立历史",
            Self::Continue => "沿用所选历史",
            Self::Check => "校验全部数据",
            Self::Extract => "取回普通目录…",
            Self::Export => "迁出全部历史…",
            Self::Restore => "恢复为新世界",
            Self::Play => "创建长期副本",
        }
    }
    fn progress(self) -> &'static str {
        match self {
            Self::Create => "正在创建并验证备份库…",
            Self::Open => "正在解锁并读取备份…",
            Self::Save | Self::Continue => "正在备份并核对世界文件，请保持游戏关闭…",
            Self::Check => "正在检查备份库的所有文件…",
            Self::Extract => "正在提取并核对存档…",
            Self::Export => "正在复制并校验全部备份…",
            Self::Restore => "正在添加新存档，请保持游戏关闭…",
            Self::Play => "正在准备游戏副本和存档…",
        }
    }
}

struct RestoreForm {
    picker: Picker,
    selected: Option<String>,
    games: Vec<InstanceSummary>,
    review: Option<Result<RecoveryTarget, String>>,
    epoch: u64,
    name: Entity<InputState>,
}
struct Panel {
    window: AnyWindowHandle,
    focus: FocusHandle,
    scroll: ScrollHandle,
    svc: Arc<AppService>,
    files: FileWork,
    owner: Option<WeakEntity<Desktop>>,
    world: Option<WorldContext>,
    game_link: Option<Picker>,
    places: HistoryPlaces,
    fetching_places: bool,
    places_error: Option<String>,
    place_page: usize,
    known: Option<HistoryPlace>,
    history_base: Option<PathBuf>,
    incoming_repository: Option<PathBuf>,
    dropped: bool,
    opening_existing: bool,
    skip_auto: bool,
    cycle: Option<Cycle>,
    managing: bool,
    review: Option<Review>,
    lineage: std::collections::BTreeSet<String>,
    lineage_page: usize,
    external: external::Browser,
    store: Option<Arc<Store>>,
    catalog: Option<Catalog>,
    selected: Option<String>,
    scope: Scope,
    matches: Vec<usize>,
    timeline: UniformListScrollHandle,
    query: Entity<InputState>,
    details: bool,
    tools: bool,
    show_location: bool,
    show_scope: bool,
    show_sources: bool,
    target: RestoreForm,
    _subscriptions: Vec<Subscription>,
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    note: Entity<InputState>,
    busy: bool,
    progress: Option<&'static str>,
    confirm: Option<Action>,
    message: Option<Result<String, String>>,
    output: Option<PathBuf>,
}

fn secret(w: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder("输入备份口令")
            .masked(true)
    })
}
pub(crate) fn open(
    svc: Arc<AppService>,
    files: FileWork,
    owner: WeakEntity<Desktop>,
    world: Option<WorldContext>,
    w: &mut Window,
    cx: &mut App,
) {
    show(svc, files, Some(owner), world, None, w, cx);
}
pub(crate) fn open_server(
    svc: Arc<AppService>,
    files: FileWork,
    root: PathBuf,
    w: &mut Window,
    cx: &mut App,
) {
    show(svc, files, None, None, Some(root), w, cx);
}
pub(crate) fn dropped(
    svc: Arc<AppService>,
    files: FileWork,
    owner: WeakEntity<Desktop>,
    path: PathBuf,
    kind: ylmcl_app::intake::Kind,
    w: &mut Window,
    cx: &mut App,
) {
    let panel = show(svc, files, Some(owner), None, None, w, cx);
    panel.update(cx, |s, cx| {
        if kind == ylmcl_app::intake::Kind::Repository {
            s.incoming_repository = Some(path);
            s.dropped = true;
            s.opening_existing = true;
            s.skip_auto = true;
            cx.notify()
        } else {
            s.review_dropped(path, kind, cx)
        }
    });
}

fn show(
    svc: Arc<AppService>,
    files: FileWork,
    owner: Option<WeakEntity<Desktop>>,
    world: Option<WorldContext>,
    server: Option<PathBuf>,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Panel> {
    let panel = cx.new(|cx| {
        let picker = picker::new(w, cx);
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("查找世界、游戏或备注"));
        let target_name = cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名"));
        let mut subscriptions = vec![
            cx.subscribe(&target_name, |s: &mut Panel, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && matches!(s.confirm, Some(Action::Restore | Action::Play))
                {
                    s.message = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&picker, |s: &mut Panel, _, e: &Confirm, cx| {
                if !s.busy
                    && matches!(s.confirm, Some(Action::Restore | Action::Play))
                    && s.target.games.iter().any(|g| g.id == e.0)
                {
                    s.target.selected = Some(e.0.clone());
                    s.prepare_target(cx);
                }
            }),
            cx.subscribe(&query, |s: &mut Panel, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.filter(cx);
                    cx.notify()
                }
            }),
        ];
        // A direct route from the library's backup chooser to a game's
        // save list. This picker never changes the restore or launch target.
        let game_link = if world.is_none() && server.is_none() {
            let picker = picker::new(w, cx);
            subscriptions
                .push(cx.subscribe(&picker, |_: &mut Panel, _, _: &Confirm, cx| cx.notify()));
            Some(picker)
        } else {
            None
        };
        let mut state = Panel {
            game_link,
            window: w.window_handle(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            svc,
            files,
            owner,
            world,
            places: Default::default(),
            fetching_places: false,
            places_error: None,
            place_page: 0,
            known: None,
            history_base: None,
            incoming_repository: None,
            dropped: false,
            opening_existing: false,
            skip_auto: false,
            cycle: None,
            managing: false,
            review: None,
            lineage: Default::default(),
            lineage_page: 0,
            external: external::Browser::new(server, w, cx),
            store: None,
            catalog: None,
            selected: None,
            scope: Scope::All,
            matches: vec![],
            timeline: Default::default(),
            query,
            details: false,
            tools: false,
            show_location: false,
            show_scope: false,
            show_sources: false,
            target: RestoreForm {
                picker,
                games: vec![],
                selected: None,
                review: None,
                epoch: 0,
                name: target_name,
            },
            _subscriptions: subscriptions,
            password: secret(w, cx),
            repeat: secret(w, cx),
            note: cx.new(|cx| InputState::new(w, cx).placeholder("例如：升级模组前")),
            busy: false,
            progress: None,
            confirm: None,
            message: None,
            output: None,
        };
        state.read_places(cx);
        state
    });
    let result = panel.clone();
    w.open_dialog(cx, move |dlg, w, cx| {
        let s = panel.read(cx);
        let wide = s.managing
            || s.external.visible
            || s.confirm
                .is_some_and(|a| matches!(a, Action::Play | Action::Restore))
            || (s.store.is_some() && s.confirm.is_none());
        dlg.title(s.heading())
            .centered()
            .w((w.viewport_size().width - px(56.)).min(px(if wide { 852. } else { 640. })))
            .keyboard(!s.busy)
            .overlay_closable(false)
            .close_button(!s.busy)
            .child(panel.clone())
    });
    result
}
fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn date(p: &Point) -> String {
    history_time(p.record.captured_ms)
}
fn history_time(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "时间未知".into())
}
fn single(p: &Point) -> bool {
    match &p.record.evidence {
        history::Evidence::OfflineWorldV1 => true,
        history::Evidence::ArchiveV1(v) => v.roots.len() == 1,
    }
}

impl Panel {
    fn top(&self) {
        self.scroll.set_offset(point(px(0.), px(0.)))
    }
    fn current(&self) -> Option<&Point> {
        let selected = self.selected.as_ref()?;
        self.catalog
            .as_ref()?
            .points
            .iter()
            .find(|p| p.record.event == *selected)
    }
    fn visible_point(&self) -> Option<&Point> {
        let selected = self.selected.as_ref()?;
        let items = &self.catalog.as_ref()?.points;
        self.matches
            .iter()
            .map(|i| &items[*i])
            .find(|p| p.record.event == *selected)
    }
    fn source(&self) -> Option<&World> {
        self.world.as_ref().filter(|c| !c.shared)?.source.as_ref()
    }
    fn same_folder(&self, p: &Point) -> bool {
        self.world.as_ref().is_some_and(|c| {
            c.game.id == p.record.origin.instance
                && c.source
                    .as_ref()
                    .is_some_and(|w| w.folder == p.record.origin.folder)
        })
    }
    fn read_places(&mut self, cx: &mut Context<Self>) {
        if self.fetching_places {
            return;
        }
        self.fetching_places = true;
        let svc = self.svc.clone();
        let task = self
            .files
            .run(move || svc.history_places().map_err(|e| e.message));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.fetching_places = false;
                s.places_error = None;
                match result {
                    Ok(p) => {
                        s.places = p;
                        s.place_page = 0;
                    }
                    Err(e) => s.places_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn select(&mut self, c: Catalog, cx: &App) {
        let selected = c
            .points
            .iter()
            .find(|p| self.same_folder(p))
            .or_else(|| c.points.first());
        self.selected = selected.map(|p| p.record.event.clone());
        self.scope = Scope::All;
        self.catalog = Some(c);
        self.filter(cx);
    }
    /// A new backup must remain visible even when the last search excluded it.
    /// Call only from the completion of an explicit write, never during browsing.
    fn select_saved(&mut self, catalog: Catalog, event: String, cx: &mut Context<Self>) {
        self.reset_feedback();
        self.catalog = Some(catalog);
        self.selected = Some(event);
        self.scope = Scope::All;
        self.show_scope = false;
        if !self.query.read(cx).value().is_empty() {
            let _ = self.window.update(cx, |_, w, cx| {
                self.query.update(cx, |q, cx| q.set_value("", w, cx))
            });
        }
        self.filter(cx);
    }
    fn filter(&mut self, cx: &App) {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let mut hits = vec![];
        self.timeline = Default::default();
        if let Some(c) = &self.catalog {
            let selected = self.current();
            for (i, p) in c.points.iter().enumerate() {
                let origin = &p.record.origin;
                if selected.is_none_or(|v| self.scope.includes(&v.record, &p.record))
                    && (query.is_empty()
                        || [
                            &origin.title,
                            &origin.instance_name,
                            &origin.folder,
                            &p.record.note,
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query))
                        || date(p).contains(&query))
                {
                    hits.push(i);
                }
            }
            if let Some(i) = selected.and_then(|selected| {
                hits.iter()
                    .position(|n| c.points[*n].record.event == selected.record.event)
            }) {
                self.timeline.scroll_to_item(i, ScrollStrategy::Center);
            }
        }
        self.matches = hits;
    }
    fn can_restore(&self, cx: &App) -> bool {
        self.owner
            .as_ref()
            .and_then(|v| v.upgrade())
            .is_some_and(|d| {
                d.read(cx)
                    .shelf
                    .as_ref()
                    .is_some_and(|s| s.rows.iter().any(|r| !r.instance.id.starts_with("trial-")))
            })
    }
    fn reset_feedback(&mut self) {
        self.output = None;
        self.message = None;
        self.details = false;
        self.show_location = false;
        self.top();
    }
    fn switch_store(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.focus.focus(w, cx);
        self.store = None;
        self.catalog = None;
        self.selected = None;
        self.cycle = None;
        self.review = None;
        self.lineage.clear();
        self.lineage_page = 0;
        self.managing = false;
        self.show_scope = false;
        self.show_sources = false;
        self.tools = false;
        self.matches.clear();
        self.confirm = None;
        self.opening_existing = false;
        self.skip_auto = false;
        self.known = None;
        self.incoming_repository = None;
        self.dropped = false;
        self.reset_feedback();
        self.password = secret(w, cx);
        self.repeat = secret(w, cx);
        self.query.update(cx, |q, cx| q.set_value("", w, cx));
        self.external.clear_secret(w, cx);
        self.read_places(cx);
    }
}
