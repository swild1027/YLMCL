#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod disclosure;
mod player;
mod portrait;
mod preferences;
use preferences::LaunchWindow;
mod server;
mod session_window;
mod view;

use gpui_kit::*;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{LaunchRequest, LaunchStage, LaunchState};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Player,
    Operator,
}

enum Event {
    Shelf(Result<player::Shelf, String>),
    Desk(Result<server::Desk, String>),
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
    shelf: Option<player::Shelf>,
    desk: Option<server::Desk>,
    player_busy: bool,
    server_busy: bool,
    launching: bool,
    player_note: String,
    server_note: String,
    server_refresh: Option<Task<()>>,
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
                            }
                            Event::Desk(result) => {
                                this.server_busy = false;
                                match result {
                                    Ok(desk) => {
                                        this.server_note.clear();
                                        this.desk = Some(desk);
                                        this.schedule_server_refresh(cx)
                                    }
                                    Err(e) => this.server_note = e,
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
            server_refresh: None,
            window: window.window_handle(),
            search,
            _search_events,
            service,
            runtime,
            data,
            send,
            page: Page::Player,
            shelf: None,
            desk: None,
            player_busy: false,
            server_busy: false,
            launching: false,
            player_note: String::new(),
            server_note: String::new(),
            landscape: Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../frontend/src/assets/taiga-valley.webp").to_vec(),
            )),
        };
        this.refresh_player(None);
        this
    }
    fn refresh_player(&mut self, id: Option<String>) {
        if self.player_busy {
            return;
        }
        self.player_busy = true;
        let service = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let _ = send.send(Event::Shelf(player::shelf(service, id).await));
        });
    }
    fn schedule_server_refresh(&mut self, cx: &mut Context<Self>) {
        self.server_refresh = None;
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        if self.page != Page::Operator || desk.selected.is_none() {
            return;
        }
        // Observation is scoped to the visible workbench, never to the lifetime
        // of the server. A single outstanding read bounds slow manager calls.
        let delay = match desk.state.as_str() {
            "starting" | "stopping" => 500,
            "running" => 1100,
            _ => 4000,
        };
        let timer = cx.background_executor().timer(Duration::from_millis(delay));
        self.server_refresh = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |view, _| {
                if view.page == Page::Operator && !view.server_busy {
                    let id = view.desk.as_ref().and_then(|d| d.selected.clone());
                    view.refresh_server(id, None);
                }
            });
        }));
    }
    fn open_suite_package(&mut self, cx: &mut Context<Self>) {
        if self.server_busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("载入已签名的服主套件".into()),
        });
        let data = self.data.clone();
        let runtime = self.runtime.clone();
        self.server_refresh = None;
        self.server_busy = true;
        cx.spawn(async move |view, cx| {
            let result = async {
                let paths = picker
                    .await
                    .map_err(|_| "文件选择器已关闭".to_owned())?
                    .map_err(|e| e.to_string())?;
                let Some(path) = paths.and_then(|mut p| p.pop()) else {
                    return Ok(None);
                };
                runtime
                    .spawn_blocking(move || {
                        ylmcl_desktop_host::suite_install::install(&data, &path)?;
                        server::load(&data, None).map(Some)
                    })
                    .await
                    .map_err(|e| e.to_string())?
            }
            .await;
            let _ = view.update(cx, |view, cx| {
                view.server_busy = false;
                match result {
                    Ok(Some(desk)) => {
                        view.desk = Some(desk);
                        view.server_note.clear()
                    }
                    Ok(None) => {}
                    Err(e) => view.server_note = e,
                }
                view.schedule_server_refresh(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn refresh_server(&mut self, id: Option<String>, action: Option<bool>) {
        if self.server_busy {
            return;
        }
        self.server_busy = true;
        let data = self.data.clone();
        let send = self.send.clone();
        self.runtime.spawn_blocking(move || {
            let result = (|| {
                if let Some(start) = action {
                    let id = id.as_ref().ok_or("请选择服务器")?;
                    let request = uuid::Uuid::new_v4().simple().to_string();
                    server::control(&data, id, start, &request)?;
                }
                server::load(&data, id)
            })();
            let _ = send.send(Event::Desk(result));
        });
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
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--data-dir")) {
        return Err("用法：ylmcl-gpui --data-dir <独立测试资料的绝对路径>".into());
    }
    let data = PathBuf::from(args.next().ok_or("缺少资料目录")?);
    if !data.is_absolute() || args.next().is_some() {
        return Err("需要一个绝对资料目录".into());
    }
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
    application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(assets::Assets)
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
                    cx.new(|cx| Desktop::new(data, service, handle, settings, window, cx))
                },
            )
            .expect("创建原生工作台");
            cx.activate(true);
        });
    Ok(())
}
