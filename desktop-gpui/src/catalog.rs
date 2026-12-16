//! Native game acquisition uses the same manifest, independent loader lanes,
//! install predicate, deduplicated creation, and job receipts as the old shell.
mod browse;
pub(crate) mod facts;
mod manual;
pub(crate) mod plan;
mod releases;
mod view;
use crate::picker::Field as Select;
use crate::picker::{self, Choice, Confirm, Picker};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    *,
};
use releases::{loader_icon, releases};
use std::sync::Arc;
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    ComponentCatalogEntry, ComponentCatalogRequest, CreateAndInstallRequest, CreateInstanceRequest,
    GameCatalogRequest, GameVersionEntry, InstanceComponent,
};
const LANES: [(&str, &str); 3] = [
    ("fabric", "Fabric"),
    ("forge", "Forge"),
    ("neoforge", "NeoForge"),
];
pub enum CatalogEvent {
    ManualCreated,
    Changed,
    Open(String),
    Job(String),
    OpenJob(String),
}
impl EventEmitter<CatalogEvent> for Catalog {}
struct Lane {
    fold: crate::disclosure::Disclosure,
    art: Arc<Image>,
    choices: Vec<Choice>,
    limit: usize,
    entry: Option<ComponentCatalogEntry>,
    loading: bool,
    error: Option<String>,
    request: Option<tokio::task::AbortHandle>,
}
// Only an explicit creation in this form can be continued here. Identically
// named games in the library are never candidates.
struct Created {
    id: String,
    plan: CreateInstanceRequest,
    job: Option<String>,
}

pub struct Catalog {
    service: Arc<AppService>,
    runtime: Handle,
    window: AnyWindowHandle,
    query: Entity<InputState>,
    groups: [crate::disclosure::Disclosure; 5],
    limits: [usize; 5],
    search_limit: usize,
    featured: Vec<String>,
    blocks: [Arc<Image>; 6],
    browse_scroll: ScrollHandle,
    config_scroll: ScrollHandle,
    return_focus: Option<(String, FocusHandle, Point<Pixels>)>,
    back_focus: FocusHandle,
    remembered: std::collections::HashMap<String, Option<(usize, String)>>,
    advanced: crate::disclosure::Disclosure,
    java: Entity<InputState>,
    known: Picker,
    runtimes: Vec<Choice>,
    java_error: Option<String>,
    pending: plan::Confirmation,

    games: Vec<GameVersionEntry>,
    game: Option<String>,
    lanes: [Lane; 3],
    epoch: u64,
    loader: Option<(usize, String)>,
    name: Entity<InputState>,
    catalog_busy: bool,
    catalog_error: Option<String>,
    note: Option<String>,
    submitting: bool,

    receipt: Option<Created>,
    _subscriptions: Vec<Subscription>,
}
impl Catalog {
    pub fn new(
        service: Arc<AppService>,
        runtime: Handle,
        data: std::path::PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索版本，如 1.21.1"));
        let java = cx.new(|cx| InputState::new(w, cx).placeholder("按安装要求选择 Java"));
        let known = picker::new(w, cx);

        let lanes = std::array::from_fn(|ix| Lane {
            fold: Default::default(),
            art: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                loader_icon(ix).to_vec(),
            )),
            choices: vec![],
            limit: 12,
            entry: None,
            loading: false,
            error: None,
            request: None,
        });
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("留空使用版本名称"));
        let subs = vec![
            cx.subscribe(&query, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.search_limit = 40;
                    s.browse_scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify()
                }
            }),
            cx.subscribe(&name, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&java, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&known, |s: &mut Self, _, Confirm(v): &Confirm, cx| {
                let v = v.clone();
                let i = s.java.clone();
                let win = s.window;
                cx.defer(move |cx| {
                    let _ = win.update(cx, |_, w, cx| i.update(cx, |i, cx| i.set_value(v, w, cx)));
                });
            }),
        ];
        let mut s = Self {
            service,
            runtime,
            window: w.window_handle(),
            query,
            groups: Default::default(),
            limits: [40; 5],
            search_limit: 40,
            featured: vec![],
            blocks: browse::blocks(),
            browse_scroll: ScrollHandle::new(),
            config_scroll: ScrollHandle::new(),
            return_focus: None,
            back_focus: cx.focus_handle(),
            remembered: Default::default(),
            advanced: Default::default(),
            java,
            known,
            runtimes: vec![],
            java_error: None,
            pending: plan::Confirmation::new(data),

            games: vec![],
            game: None,
            lanes,
            epoch: 0,
            loader: None,
            name,
            catalog_busy: false,
            catalog_error: None,
            note: None,
            submitting: false,

            receipt: None,
            _subscriptions: subs,
        };
        s.read_pending(cx);
        s.fetch_games(cx);
        s
    }
    pub fn leave(&self, cx: &mut Context<Self>) {
        self.known.update(cx, |p, cx| p.close(cx));
    }
    pub fn enter(&mut self, w: &Window, _: &mut Context<Self>) {
        self.window = w.window_handle();
    }
    fn fetch_games(&mut self, cx: &mut Context<Self>) {
        if self.catalog_busy {
            return;
        }
        self.catalog_busy = true;
        self.catalog_error = None;
        let service = self.service.clone();
        let task = self.runtime.spawn(async move {
            service
                .game_catalog(GameCatalogRequest::default())
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.catalog_busy = false;
                match r {
                    Ok(snapshot) => {
                        s.featured = [snapshot.latest_release, snapshot.latest_snapshot]
                            .into_iter()
                            .flatten()
                            .collect();
                        s.featured.dedup();
                        s.games = snapshot.versions;
                        if s.games.is_empty() {
                            s.catalog_error = snapshot
                                .empty_reason
                                .or_else(|| Some("来源未返回可选版本。".into()));
                        }
                    }
                    Err(e) => s.catalog_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn choose_game(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.games.iter().any(|g| g.id == id) {
            return;
        }
        self.loader = self.remembered.get(&id).cloned().flatten();
        self.game = Some(id);
        self.config_scroll.set_offset(point(px(0.), px(0.)));
        self.epoch += 1;
        self.note = None;
        for lane in &mut self.lanes {
            if let Some(task) = lane.request.take() {
                task.abort()
            }
            lane.fold = Default::default();
            lane.choices.clear();
            lane.limit = 12;
            lane.entry = None;
            lane.error = None;
            lane.loading = false
        }
        for ix in 0..3 {
            self.fetch_lane(ix, cx)
        }

        cx.notify()
    }
    fn fetch_lane(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.lanes[ix].loading {
            return;
        }
        let Some(game) = self.game.clone() else {
            return;
        };
        let service = self.service.clone();
        let epoch = self.epoch;
        let id = LANES[ix].0;
        self.lanes[ix].loading = true;
        self.lanes[ix].error = None;
        let task = self.runtime.spawn(async move {
            let result = service
                .component_catalog(ComponentCatalogRequest {
                    game_version: game.clone(),
                    component_ids: vec![id.into()],
                })
                .await
                .map_err(|e| e.message)?;
            let warning = (!result.failures.is_empty()).then(|| {
                result
                    .failures
                    .iter()
                    .map(|f| f.message.as_str())
                    .collect::<Vec<_>>()
                    .join("；")
            });
            let entry = result
                .components
                .into_iter()
                .find(|e| e.game_version == game && e.id == id);
            Ok((entry, warning))
        });
        self.lanes[ix].request = Some(task.abort_handle());
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.epoch == epoch {
                    let lane = &mut s.lanes[ix];
                    lane.request = None;
                    lane.loading = false;
                    match r {
                        Ok((entry, warning)) => {
                            lane.choices = entry.as_ref().map(releases).unwrap_or_default();
                            lane.entry = entry;
                            lane.error = warning
                        }
                        Err(e) => {
                            lane.entry = None;
                            lane.error = Some(e)
                        }
                    }

                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn request(&self, cx: &App) -> Option<CreateInstanceRequest> {
        let game = self.game.as_ref()?;
        let value = self.name.read(cx).value();
        let name = value.trim();
        let mut req = CreateInstanceRequest::new(
            if name.is_empty() {
                self.suggested()
            } else {
                name.to_owned()
            },
            game,
        );
        if let Some((ix, v)) = &self.loader {
            if self.lanes[*ix].loading {
                return None;
            }
            let entry = self.lanes[*ix].entry.as_ref()?;
            if !entry.can_try_install()
                || entry.game_version != *game
                || !entry.versions.contains(v)
            {
                return None;
            }
            req.components.push(InstanceComponent {
                id: entry.id.clone(),
                version: v.clone(),
                source: Some(entry.source_id.clone()),
            });
        }
        Some(req)
    }
    fn submit(&mut self, install: bool, cx: &mut Context<Self>) {
        let Some(req) = self.request(cx) else { return };
        if self.submitting || self.pending.visible() || self.pending.reading {
            return;
        }
        if let Some(saved) = self.receipt.as_ref().filter(|item| item.plan == req) {
            if !install {
                return;
            }
            if let Some(job) = &saved.job {
                cx.emit(CatalogEvent::OpenJob(job.clone()));
            } else {
                self.continue_install(saved.id.clone(), req, cx)
            }
            return;
        }
        if install {
            self.install_confirmed(None, cx);
            return;
        }
        self.submitting = true;
        self.note = None;
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            let created = svc.create_instance(req.clone())?;
            Ok::<_, ylmcl_contract::CommandError>(Created {
                id: created.id,
                plan: req,
                job: None,
            })
        });
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.submitting = false;
                match r {
                    Ok(saved) => {
                        s.receipt = Some(saved);
                        cx.emit(CatalogEvent::Changed);
                    }
                    Err(e) => s.note = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    fn continue_install(
        &mut self,
        id: String,
        plan: CreateInstanceRequest,
        cx: &mut Context<Self>,
    ) {
        self.submitting = true;
        self.note = None;
        let svc = self.service.clone();
        let java = self.java.read(cx).value();
        let installer_java = (!java.trim().is_empty()).then(|| java.trim().into());
        let task = self.runtime.spawn_blocking(move || {
            // Opening a resumable task remains a separate confirmation. A
            // cancelled or failed start never falls through to Create.
            if let Some(job) = svc.interrupted_instance_install(&id) {
                return Ok((job, true));
            }
            svc.install_created_game(&id, &plan, installer_java)
                .map(|job| (job.job_id, false))
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.submitting = false;
                match result {
                    Ok((job, interrupted)) => {
                        if let Some(saved) = &mut s.receipt {
                            saved.job = Some(job.clone())
                        }
                        if interrupted {
                            cx.emit(CatalogEvent::OpenJob(job))
                        } else {
                            cx.emit(CatalogEvent::Job(job))
                        }
                    }
                    Err(err) => s.note = Some(err),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
