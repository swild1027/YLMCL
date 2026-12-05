//! Native game acquisition uses the same manifest, independent loader lanes,
//! install predicate, deduplicated creation, and job receipts as the old shell.
mod releases;
mod view;
use crate::picker::Field as Select;
use crate::picker::{self, Choice, Confirm, Picker};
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
    Changed,
    Open(String),
    Job(String),
    OpenJob(String),
}
impl EventEmitter<CatalogEvent> for Catalog {}
struct Lane {
    fold: crate::disclosure::Disclosure,
    art: Arc<Image>,
    picker: Picker,
    entry: Option<ComponentCatalogEntry>,
    loading: bool,
    error: Option<String>,
    request: Option<tokio::task::AbortHandle>,
}
pub struct Catalog {
    service: Arc<AppService>,
    runtime: Handle,
    window: AnyWindowHandle,
    versions: Picker,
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
    last_request: Option<(CreateInstanceRequest, String)>,
    receipt: Option<(String, Option<String>)>,
    _subscriptions: Vec<Subscription>,
}
impl Catalog {
    pub fn new(
        service: Arc<AppService>,
        runtime: Handle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let versions = picker::new(w, cx);
        let lanes = std::array::from_fn(|ix| Lane {
            fold: Default::default(),
            art: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                loader_icon(ix).to_vec(),
            )),
            picker: picker::new(w, cx),
            entry: None,
            loading: false,
            error: None,
            request: None,
        });
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("使用游戏版本作为实例名称"));
        let mut subs = vec![cx.subscribe(&versions, |s, _, e: &Confirm, cx| {
            let Confirm(v) = e;
            if !s.submitting && s.game.as_ref() != Some(v) {
                s.choose_game(v.clone(), cx)
            }
        })];
        for (ix, lane) in lanes.iter().enumerate() {
            subs.push(cx.subscribe(&lane.picker, move |s, _, e: &Confirm, cx| {
                if !s.submitting {
                    let Confirm(v) = e;
                    {
                        s.loader = Some((ix, v.clone()));
                        s.note = None;
                        s.sync_choices(false, cx);
                        cx.notify()
                    }
                }
            }));
        }
        subs.push(cx.subscribe(&name, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        }));
        let mut s = Self {
            service,
            runtime,
            window: w.window_handle(),
            versions,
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
            last_request: None,
            receipt: None,
            _subscriptions: subs,
        };
        s.fetch_games(cx);
        s
    }
    pub fn leave(&self, cx: &mut Context<Self>) {
        self.versions.update(cx, |s, cx| s.close(cx));
        for l in &self.lanes {
            l.picker.update(cx, |s, cx| s.close(cx))
        }
    }
    pub fn enter(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.window = w.window_handle();
        self.sync_choices(true, cx)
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
                        let latest = snapshot.latest_release;
                        s.games = snapshot.versions;
                        if s.games.is_empty() {
                            s.catalog_error = snapshot.empty_reason;
                        } else if s.game.is_none()
                            && let Some(default) = latest
                                .filter(|v| s.games.iter().any(|g| &g.id == v))
                                .or_else(|| s.games.first().map(|g| g.id.clone()))
                        {
                            s.choose_game(default, cx)
                        }
                        s.sync_choices(true, cx);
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
        self.game = Some(id);
        self.loader = None;
        self.epoch += 1;
        self.note = None;
        for lane in &mut self.lanes {
            if let Some(task) = lane.request.take() {
                task.abort()
            }
            lane.fold = Default::default();
            lane.entry = None;
            lane.error = None;
            lane.loading = false
        }
        for ix in 0..3 {
            self.fetch_lane(ix, cx)
        }
        self.sync_choices(false, cx);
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
                            lane.entry = entry;
                            lane.error = warning
                        }
                        Err(e) => {
                            lane.entry = None;
                            lane.error = Some(e)
                        }
                    }
                    s.sync_lane(ix, cx);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn sync_choices(&self, games: bool, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    if games {
                        let rows = s
                            .games
                            .iter()
                            .map(|g| {
                                Choice::new(
                                    &g.id,
                                    &g.id,
                                    format!(
                                        "{}　{}",
                                        channel(g),
                                        g.released.get(..10).unwrap_or(&g.released)
                                    ),
                                )
                            })
                            .collect();
                        picker::sync(&s.versions, rows, s.game.as_ref(), w, cx)
                    }
                    for (ix, lane) in s.lanes.iter().enumerate() {
                        let rows = lane.entry.as_ref().map(releases).unwrap_or_default();
                        picker::sync(
                            &lane.picker,
                            rows,
                            s.loader.as_ref().filter(|(i, _)| *i == ix).map(|(_, v)| v),
                            w,
                            cx,
                        );
                    }
                    cx.notify()
                });
            });
        });
    }
    fn sync_lane(&self, ix: usize, cx: &mut Context<Self>) {
        let epoch = self.epoch;
        let view = cx.weak_entity();
        let handle = self.window;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.epoch != epoch {
                        return;
                    }
                    let lane = &s.lanes[ix];
                    let rows = lane.entry.as_ref().map(releases).unwrap_or_default();
                    picker::sync(
                        &lane.picker,
                        rows,
                        s.loader.as_ref().filter(|(i, _)| *i == ix).map(|(_, v)| v),
                        w,
                        cx,
                    );
                    cx.notify()
                });
            });
        });
    }
    fn request(&self, cx: &App) -> Option<CreateInstanceRequest> {
        let game = self.game.as_ref()?;
        let value = self.name.read(cx).value();
        let name = value.trim();
        let mut req = CreateInstanceRequest::new(if name.is_empty() { game } else { name }, game);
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
        if self.submitting {
            return;
        }
        let key = match &self.last_request {
            Some((old, key)) if old == &req => key.clone(),
            _ => uuid::Uuid::new_v4().simple().to_string(),
        };
        self.last_request = Some((req.clone(), key.clone()));
        self.submitting = true;
        self.note = None;
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            if install {
                svc.create_and_install(CreateAndInstallRequest {
                    dedupe_key: key,
                    instance: req,
                    installer_java: None,
                    source_mode: None,
                })
                .map(|r| (r.instance_id, Some(r.job_id)))
            } else {
                svc.create_instance(req).map(|i| (i.id, None))
            }
        });
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.submitting = false;
                match r {
                    Ok((id, job)) => {
                        s.receipt = Some((id, job.clone()));
                        s.last_request = None;
                        s.note = Some(
                            if job.is_some() {
                                "安装任务已建立"
                            } else {
                                "实例已创建，尚未安装"
                            }
                            .into(),
                        );
                        cx.emit(CatalogEvent::Changed);
                        if let Some(job) = job {
                            cx.emit(CatalogEvent::Job(job))
                        }
                    }
                    Err(e) => s.note = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
fn channel(g: &GameVersionEntry) -> &'static str {
    match g.channel.as_str() {
        "release" => "正式版",
        "snapshot" => "快照",
        "historical" => "历史版本",
        _ => "其他版本",
    }
}
