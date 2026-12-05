#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod art;
mod catalog;
mod disclosure;
mod entry;
mod picker;
mod player;
mod portrait;
mod preferences;
use preferences::LaunchWindow;
mod server;
mod session_window;
mod transfers;
mod view;

use gpui_kit::*;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{LaunchRequest, LaunchStage, LaunchState};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Player,
    Library,
    Manage,
    Resources,
    Catalog,
    Transfers,
    Operator,
}

enum Event {
    Shelf(Result<player::Shelf, String>),
    InstallStarted(String, Result<String, String>),
    RefreshShelf,
    Launch(String),
    #[cfg(windows)]
    Visible(u32, LaunchWindow),
    GameDone(Result<String, String>),
}

struct Desktop {
    service: Arc<AppService>,
    runtime: tokio::runtime::Handle,
    data: PathBuf,
    send: UnboundedSender<Event>,
    window: AnyWindowHandle,
    search: Entity<component::input::InputState>,
    _search_events: Subscription,
    _identity_events: Subscription,
    page: Page,
    browse_return: Page,
    browse_focus: Option<FocusHandle>,
    browse_scroll: Point<Pixels>,
    scroll: ScrollHandle,
    shelf: Option<player::Shelf>,
    manager: Option<Entity<player::manage::Manage>>,
    manage_from: Page,
    library_search: Entity<component::input::InputState>,
    _library_sub: Subscription,
    pools: Option<Result<ylmcl_contract::ListVersionPoolsResponse, String>>,
    pool_epoch: u64,
    only_favorites: bool,
    resources: Option<Entity<player::resources::Resources>>,
    resource_art: [Arc<Image>; 3],
    return_focus: Option<FocusHandle>,
    catalog: Option<Entity<catalog::Catalog>>,
    catalog_sub: Option<Subscription>,
    transfers: Option<Entity<transfers::Transfers>>,
    transfers_sub: Option<Subscription>,
    player_pending: Option<Option<String>>,
    starting_install: bool,
    operator: Option<Entity<server::workspace::Workspace>>,
    operator_sub: Option<Subscription>,
    player_busy: bool,
    launching: bool,
    player_note: String,
    landscape: Arc<Image>,
    portrait: Entity<portrait::Portrait>,
    settings: Entity<preferences::Panel>,
    sidebar_poster: Option<Arc<RenderImage>>,
    portrait_trigger: FocusHandle,
    identity_trigger: FocusHandle,
}

impl Desktop {
    fn new(
        data: PathBuf,
        service: Arc<AppService>,
        runtime: tokio::runtime::Handle,
        settings: Entity<preferences::Panel>,
        start_operator: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (send, mut events) = unbounded_channel();
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| {
                        match event {
                            Event::Shelf(result) => {
                                this.player_busy = false;
                                match result {
                                    Ok(shelf) => {
                                        this.player_note = shelf.issues.join(" · ");
                                        this.portrait.update(cx, |v, cx| match &shelf.appearance {
                                            Ok(target) => v.select(target.clone(), cx),
                                            Err(_) => v.clear_target(cx),
                                        });
                                        this.shelf = Some(shelf)
                                    }
                                    Err(e) => this.player_note = e,
                                }
                                if let Some(id) = this.player_pending.take() {
                                    this.refresh_player(id)
                                }
                            }
                            Event::InstallStarted(owner, result) => {
                                this.starting_install = false;
                                match result {
                                    Ok(job) => {
                                        let show = this.page == Page::Player
                                            && this.shelf.as_ref().and_then(|s| {
                                                s.selected.as_ref().or_else(|| {
                                                    s.rows.first().map(|r| &r.instance.id)
                                                })
                                            }) == Some(&owner);
                                        this.observe_new_job(job, show, cx)
                                    }
                                    Err(e) => this.player_note = e,
                                }
                            }
                            Event::RefreshShelf => {
                                if this.shelf.is_some() {
                                    this.refresh_player(None)
                                }
                            }
                            #[cfg(windows)]
                            Event::Visible(pid, policy) => {
                                let view = cx.entity();
                                let window = this.window;
                                cx.defer(move |cx| {
                                    session_window::on_game_window(pid, policy, view, window, cx)
                                });
                            }
                            Event::Launch(message) => this.player_note = message,
                            Event::GameDone(result) => {
                                cx.defer(session_window::restore);
                                this.launching = false;
                                this.player_note = result.unwrap_or_else(|e| e);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let search = cx
            .new(|cx| component::input::InputState::new(window, cx).placeholder("查找名称或版本"));
        let _search_events = cx.subscribe(&search, |_, _, event, cx| {
            if matches!(event, component::input::InputEvent::Change) {
                cx.notify()
            }
        });
        let library_search = cx
            .new(|cx| component::input::InputState::new(window, cx).placeholder("查找名称或版本"));
        let _library_sub = cx.subscribe(&library_search, |_, _, e, cx| {
            if matches!(e, component::input::InputEvent::Change) {
                cx.notify()
            }
        });
        let portrait = cx.new(|cx| {
            let mut p = portrait::Portrait::new(service.clone(), runtime.clone(), data.clone(), cx);
            p.bind_window(window, cx);
            p
        });
        let _identity_events = cx
            .subscribe(&portrait, |_, _, _: &portrait::IdentityChanged, cx| {
                cx.notify()
            });
        let mut this = Self {
            settings,
            _identity_events,
            portrait,
            sidebar_poster: None,
            portrait_trigger: cx.focus_handle(),
            identity_trigger: cx.focus_handle(),
            window: window.window_handle(),
            search,
            _search_events,
            service,
            runtime,
            data,
            send,
            page: Page::Player,
            browse_return: Page::Player,
            browse_focus: None,
            browse_scroll: point(px(0.), px(0.)),
            scroll: ScrollHandle::new(),
            shelf: None,
            library_search,
            _library_sub,
            pools: None,
            pool_epoch: 0,
            only_favorites: false,
            resources: None,
            resource_art: player::resources::items(),
            manager: None,
            manage_from: Page::Player,
            return_focus: None,
            catalog: None,
            catalog_sub: None,
            transfers: None,
            transfers_sub: None,
            player_pending: None,
            starting_install: false,
            operator: None,
            operator_sub: None,
            player_busy: false,
            launching: false,
            player_note: String::new(),
            landscape: Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../frontend/src/assets/taiga-valley.webp").to_vec(),
            )),
        };
        if start_operator {
            this.open_operator(window, cx)
        } else {
            this.refresh_player(None)
        };
        this
    }
    fn refresh_player(&mut self, id: Option<String>) {
        if self.player_busy {
            if id.is_some() || self.player_pending.is_none() {
                self.player_pending = Some(id)
            }
            return;
        }
        self.player_busy = true;
        let service = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let _ = send.send(Event::Shelf(player::shelf(service, id).await));
        });
    }
    fn leave_transfers(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = &self.transfers {
            t.update(cx, |v, _| v.leave());
        }
    }
    fn leave_catalog(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = &self.catalog {
            c.update(cx, |c, cx| c.leave(cx));
        }
    }
    fn home(&mut self, cx: &mut Context<Self>) {
        self.leave_catalog(cx);
        self.leave_transfers(cx);
        self.page = Page::Player;
        self.refresh_player(None);
        cx.notify()
    }
    fn open_transfers(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.leave_catalog(cx);
        if self.transfers.is_none() {
            let t =
                cx.new(|_| transfers::Transfers::new(self.service.clone(), self.runtime.clone()));
            self.transfers_sub = Some(cx.subscribe(&t, |s, t, e: &transfers::ShowInstance, cx| {
                t.update(cx, |v, _| v.leave());
                s.page = Page::Player;
                s.refresh_player(Some(e.0.clone()));
                cx.notify()
            }));
            self.transfers = Some(t);
        }
        if self.page != Page::Transfers {
            self.browse_return = self.page;
            self.browse_scroll = self.scroll.offset();
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        self.page = Page::Transfers;
        self.transfers
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.open(id, cx));
        cx.notify()
    }
    fn return_from_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave_transfers(cx);
        self.page = self.browse_return;
        if let Some(c) = self.catalog.as_ref().filter(|_| self.page == Page::Catalog) {
            c.update(cx, |v, cx| v.enter(w, cx))
        }
        let focus = self.browse_focus.take();
        let offset = self.browse_scroll;
        let scroll = self.scroll.clone();
        w.on_next_frame(move |w, cx| {
            scroll.set_offset(offset);
            if let Some(f) = focus {
                f.focus(w, cx)
            }
            w.refresh()
        });
        cx.notify()
    }
    fn observe_new_job(&mut self, id: String, show: bool, cx: &mut Context<Self>) {
        if show {
            self.open_transfers(Some(id.clone()), cx)
        }
        let svc = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn(async move {
            match svc.wait_download(&id).await {
                Ok(_) => {
                    let _ = send.send(Event::RefreshShelf);
                }
                Err(e) => ylmcl_storage::diagnostic!("任务终态观察失败：{}", e.message),
            }
        });
    }
    fn install_existing(&mut self, id: String, cx: &mut Context<Self>) {
        if self.starting_install {
            return;
        }
        self.starting_install = true;
        let svc = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn_blocking(move || {
            let result = svc
                .start_instance_install(&id)
                .map(|r| r.job_id)
                .map_err(|e| e.message);
            let _ = send.send(Event::InstallStarted(id, result));
        });
        cx.notify()
    }
    fn open_catalog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave_transfers(cx);
        if self.catalog.is_none() {
            let catalog = cx
                .new(|cx| catalog::Catalog::new(self.service.clone(), self.runtime.clone(), w, cx));
            self.catalog_sub = Some(cx.subscribe(
                &catalog,
                |s, _, e: &catalog::CatalogEvent, cx| {
                    match e {
                        catalog::CatalogEvent::Open(id) => {
                            s.page = Page::Player;
                            s.refresh_player(Some(id.clone()))
                        }
                        catalog::CatalogEvent::Changed => s.refresh_player(None),
                        catalog::CatalogEvent::Job(job) => {
                            s.observe_new_job(job.clone(), s.page == Page::Catalog, cx)
                        }
                        catalog::CatalogEvent::OpenJob(job) => {
                            s.open_transfers(Some(job.clone()), cx)
                        }
                    }
                    cx.notify()
                },
            ));
            self.catalog = Some(catalog);
        }
        self.page = Page::Catalog;
        self.catalog
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.enter(w, cx));
        cx.notify()
    }
    fn open_operator(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave_catalog(cx);
        self.leave_transfers(cx);
        if self.operator.is_none() {
            let view = cx.new(|cx| {
                server::workspace::Workspace::new(
                    self.data.clone(),
                    self.service.clone(),
                    self.runtime.clone(),
                    w,
                    cx,
                )
            });
            self.operator_sub = Some(cx.subscribe(
                &view,
                |s, view, _: &server::workspace::ToPlayer, cx| {
                    view.update(cx, |v, cx| v.leave(cx));
                    s.page = Page::Player;
                    if s.shelf.is_none() {
                        s.refresh_player(None)
                    }
                    s.portrait.update(cx, |p, cx| p.set_visible(true, cx));
                    view::install_theme(s.page, cx);
                    cx.notify();
                },
            ));
            self.operator = Some(view);
        }
        self.page = Page::Operator;
        self.portrait.update(cx, |p, cx| p.set_visible(false, cx));
        view::install_theme(self.page, cx);
        self.operator
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.enter(w, cx));
        cx.notify()
    }
    fn launch(&mut self, id: String, policy: LaunchWindow) {
        if self.launching || self.player_busy {
            return;
        }
        let account = match self.shelf.as_ref().map(|s| &s.appearance) {
            Some(Ok(ylmcl_contract::AppearanceTarget::Account(id))) => Some(id.clone()),
            Some(Ok(_)) => None,
            _ => {
                self.player_note = "无法确认启动身份，请重新读取实例".into();
                return;
            }
        };
        self.launching = true;
        let service = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let result = run_game(service, id, account, policy, &send).await;
            let _ = send.send(Event::GameDone(result));
        });
    }
}

fn stage_label(stage: LaunchStage) -> &'static str {
    use LaunchStage::*;
    match stage {
        CheckingIdentity => "正在核对启动身份",
        ResolvingVersion => "正在解析游戏版本",
        SelectingJava => "正在选择 Java",
        DownloadingJava => "正在下载 Java",
        PreparingFiles => "正在准备游戏文件",
        RunningPreLaunchCommand => "正在运行启动前命令",
        StartingProcess => "正在启动游戏进程",
        WaitingForWindow => "正在等待游戏窗口",
        WindowSlow => "游戏仍在加载，等待窗口出现",
        WindowReady => "游戏窗口已出现",
        ExitedBeforeWindow => "游戏窗口出现前进程已退出",
        WindowDetectionUnavailable => "当前平台无法确认游戏窗口",
    }
}
async fn run_game(
    service: Arc<AppService>,
    id: String,
    account: Option<String>,
    policy: LaunchWindow,
    send: &UnboundedSender<Event>,
) -> Result<String, String> {
    let (settled, mut finished) = tokio::sync::oneshot::channel();
    let observe = |stage| {
        let _ = send.send(Event::Launch(stage_label(stage).into()));
    };
    let mut request = LaunchRequest::for_instance(id);
    request.account_id = account;
    let report = service
        .launch_desktop_observed(request, false, None, Some(settled), &observe)
        .await
        .map_err(|e| e.message)?;
    if report.state != LaunchState::ProcessStarted {
        return Ok(format!("游戏进程已退出：{:?}", report.exit_code));
    }
    let observed = |stage| {
        if let (Some(id), Some(session)) = (&report.instance_id, &report.session_id) {
            service
                .record_window_observation(id, session, stage)
                .map_err(|e| e.message)?;
        }
        observe(stage);
        Ok::<_, String>(())
    };
    #[cfg(windows)]
    {
        observed(LaunchStage::WaitingForWindow)?;
        let mut consecutive = 0;
        let started = std::time::Instant::now();
        let mut slow = false;
        loop {
            tokio::select! {biased;
                ended=&mut finished=>{ended.map_err(|_|"游戏进程监督已中断")?;observed(LaunchStage::ExitedBeforeWindow)?;return Ok(stage_label(LaunchStage::ExitedBeforeWindow).into())},
                _=tokio::time::sleep(Duration::from_millis(if slow{1000}else{250}))=>{
                    if ylmcl_desktop_host::game_window_visible(report.pid){consecutive+=1}else{consecutive=0}
                    if consecutive>=2{break}
                    if !slow&&started.elapsed()>=Duration::from_secs(20){slow=true;observed(LaunchStage::WindowSlow)?;}
                }
            }
        }
        observed(LaunchStage::WindowReady)?;
        let _ = send.send(Event::Visible(report.pid, policy));
    }
    #[cfg(not(windows))]
    observed(LaunchStage::WindowDetectionUnavailable)?;
    finished.await.map_err(|_| "游戏进程监督已中断")?;
    Ok("游戏会话已结束".into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Opt-in pilot: no implicit migration and no fallback to the active profile.
    let (data, start_operator) = entry::parse(std::env::args_os().skip(1))?;
    std::fs::create_dir_all(&data)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let service = Arc::new(
        AppService::new(AppConfig {
            cache: Some(data.join("cache")),
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .map_err(|e| e.message)?,
    );
    let handle = runtime.handle().clone();
    let (settings, prefs) = preferences::Panel::load(data.clone(), handle.clone());
    let shutdown_service = service.clone();
    application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(art::Art)
        .run(move |cx| {
            init(cx);
            cx.set_global(prefs);
            preferences::apply_motion(cx);
            let settings = cx.new(|_| settings);
            session_window::init(cx);
            view::install_theme(Page::Player, cx);
            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            open_window(
                session_window::options(WindowBounds::Windowed(bounds)),
                cx,
                move |window, cx| {
                    cx.new(|cx| {
                        Desktop::new(data, service, handle, settings, start_operator, window, cx)
                    })
                },
            )
            .expect("创建原生工作台");
            cx.activate(true);
        });
    // Only an actual application exit reaches this point. Parking the window
    // for a game leaves transfers and session supervision running.
    runtime.block_on(shutdown_service.shutdown());
    Ok(())
}
