#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod accounts;
mod art;
mod catalog;
mod command_core;
mod catalog_art;
mod catalog_feed;
mod catalog_session;
mod catalog_selection;
mod diagnostics;
mod disclosure;
mod download_center;
mod entry;
mod file_work;
mod home_layout;
mod intake;
mod home_scene;
mod legacy_media;
mod music;
mod java;
mod launch_java;
mod launch_feedback;
mod modules;
mod navigation;
mod notices;
mod releases;
#[cfg(all(windows,debug_assertions,feature="ui-replay"))]
mod release_qa;
mod picker;
mod player;
mod player_chrome;
mod portrait;
mod preferences;
mod resource_policy;
use preferences::LaunchWindow;
mod server;
mod session_window;
mod settings;
mod theme;
mod transfers;
mod ui;
mod view;
#[cfg(all(windows, feature = "ui-replay"))]
mod replay;

use gpui_kit::{component::WindowExt as _, *};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use ylmcl_app::AppService;
use ylmcl_contract::{LaunchRequest, LaunchStage, LaunchState};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Player,
    Library,
    Java,
    Diagnostics,
    Settings,
    Manage,
    Resources,
    Catalog,
    Transfers,
    Operator,
}

impl Page {
    fn has_portrait(self) -> bool {
        matches!(self, Self::Player | Self::Library | Self::Manage)
    }
}

enum Event {
    Shelf(u64, u64, Result<player::Shelf, String>),
    InstallStarted(Page, String, Result<String, String>),
    RefreshShelf,
    Launch(String),
    Stage(LaunchStage),
    Waiting(u64),
    SessionStarted(String),
    GameOpened(Result<String, String>),
    #[cfg(windows)]
    Visible(u32, tokio::sync::oneshot::Sender<bool>, tokio::sync::oneshot::Sender<()>),
    ExitAfterLaunch,
    BackgroundWorkContinues,
    ServerLaunchChoice(server::launch_choice::Choice),
    #[cfg(windows)]
    OpenWorkbench,
    GameDone(Result<String, Box<launch_feedback::Problem>>),
    LaunchProblem(Box<launch_feedback::Problem>),
    MissingJava(Box<launch_java::Missing>),
}

struct Desktop {
    service: Arc<AppService>,
    files: file_work::FileWork,
    runtime: tokio::runtime::Handle,
    data: PathBuf,
    send: UnboundedSender<Event>,
    window: AnyWindowHandle,
    search: Entity<component::input::InputState>,
    shelf_search_open: bool,
    _search_events: Subscription,
    _identity_events: Subscription,
    _theme_events: Subscription,
    retention: resource_policy::Retention,
    appearance_sub: Option<Subscription>,
    focus_fallback: Option<Subscription>,
    page: Page,
    browse_return: Page,
    browse_focus: Option<FocusHandle>,
    browse_scroll: Point<Pixels>,
    scroll: ScrollHandle,
    shelf: Option<player::Shelf>,
    selected_at: Option<std::time::Instant>,
    accounts_epoch: u64,
    registry_epoch: u64,
    account_overlay: bool,
    account_trigger: FocusHandle,
    manager: Option<Entity<player::manage::Manage>>,
    archives: Entity<player::archive::Archives>,
    manage_from: Page,
    library_search: Entity<component::input::InputState>,
    library_rows: player::library::Rows,
    _library_sub: Subscription,
    discovery: Entity<player::library::discovery::Discovery>,
    _discovery_events: Subscription,
    only_favorites: bool,
    compact_library: Option<bool>,
    resources: Option<Entity<player::resources::Resources>>,
    resource_art: [Arc<Image>; 5],
    center_scope: Option<player::Row>,
    source_pref: preferences::CatalogSource,
    return_focus: Option<FocusHandle>,
    manage_scroll: Point<Pixels>,
    catalog: Option<Entity<catalog::Catalog>>,
    java: Option<Entity<java::Environment>>,
    diagnostics: Option<Entity<diagnostics::Diagnostics>>,
    settings_page: Option<Entity<settings::Workspace>>,
    modules: Entity<modules::Modules>,
    _module_events: [Subscription; 2],
    trail: navigation::history::Trail,
    catalog_sub: Option<Subscription>,
    transfers: Option<Entity<transfers::Transfers>>,
    badge: transfers::Badge,
    _badge_watch: Task<()>,
    transfers_sub: Option<Subscription>,
    home_selection: player::selection::Selection,
    starting_install: bool,
    operator: Option<Entity<server::workspace::Workspace>>,
    operator_sub: Option<Subscription>,
    operator_join_sub: Option<Subscription>,
    player_busy: bool,
    launching: bool,
    missing_java: Option<launch_java::Missing>,
    last_attempt: Option<String>,
    last_launch: Option<String>,
    launch_message: String,
    launch_feedback: launch_feedback::Feedback,
    player_note: String,
    intake: intake::State,
    home_scene: Entity<home_scene::HomeScene>,
    chrome: Entity<player_chrome::Panel>,
    _chrome_updates: Subscription,
    reveal_nav: bool,
    player_focus: FocusHandle,
    home_layout: Entity<home_layout::Panel>,
    _home_layout_changes: Subscription,
    music: Entity<music::Music>,
    notices: Entity<notices::Panel>,
    _notice_events: Subscription,
    _home_scene_updates: Subscription,
    grass: Arc<Image>,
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
        files: file_work::FileWork,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (send, mut events) = unbounded_channel();
        let badge_watch = transfers::observe_badge(service.clone(), files.clone(), cx);
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| {
                        match event {
                            Event::Shelf(epoch, registry_epoch, result) => {
                                let Some(result) = this.finish_shelf_read(epoch, registry_epoch, result) else {
                                    cx.notify();
                                    return;
                                };
                                match result {
                                    Ok(shelf) => {
                                        this.player_note = shelf.issues.join(" · ");
                                        this.portrait.update(cx, |v, cx| {
                                            match shelf.appearance() {
                                                Ok(target) => v.select(target, cx),
                                                Err(_) => v.clear_target(cx),
                                            }
                                        });
                                        let rows_changed = this.shelf.as_ref().is_none_or(|prior|
                                            !Arc::ptr_eq(&prior.rows, &shelf.rows)
                                        );
                                        this.sync_shelf_views(&shelf, rows_changed, cx);
                                        if this.page == Page::Player && !cx.reduce_motion()
                                            && let Some((old,new)) = this.shelf.as_ref().and_then(player::Shelf::current).zip(shelf.current())
                                            && old.instance.id != new.instance.id
                                        {
                                            this.selected_at = Some(std::time::Instant::now());
                                        }
                                        if let Some(t) = &this.transfers {
                                            t.update(cx, |t, cx| t.shelf_ready(Some(&shelf), cx));
                                        }
                                        this.shelf = Some(shelf);
                                        this.library_rows.invalidate()
                                    }
                                    Err(e) => {
                                        if let Some(t) = &this.transfers {
                                            t.update(cx, |t, cx| t.shelf_ready(None, cx));
                                        }
                                        this.player_note = e;
                                    }
                                }
                                this.continue_file_drop(cx);
                            }
                            Event::InstallStarted(from, owner, result) => {
                                this.starting_install = false;
                                match result {
                                    Ok(job) => {
                                        let show = this.page == Page::Player
                                            && this.shelf.as_ref().and_then(|s| {
                                                s.selected.as_ref().or_else(|| {
                                                    s.rows.first().map(|r| &r.instance.id)
                                                })
                                            }) == Some(&owner);
                                        let show =
                                            show || (from == Page::Library
                                                && this.page == Page::Library)
                                                || this.page == Page::Diagnostics
                                                    && this.diagnostics.as_ref().is_some_and(|d| {
                                                        d.read(cx).has_target(&owner)
                                                    });
                                        this.observe_new_job(job, show, cx)
                                    }
                                    Err(e) => this.player_note = e,
                                }
                            }
                            Event::RefreshShelf => {
                                if this.shelf.is_some() {
                                    this.refresh_player()
                                }
                            }
                            #[cfg(windows)]
                            Event::Visible(pid, parked, reopen) => {
                                let view = cx.entity();
                                let window = this.window;
                                cx.defer(move |cx| {
                                    let _ = parked.send(session_window::on_game_window(pid, view, window, reopen, cx));
                                });
                            }
                            #[cfg(windows)]
                            Event::OpenWorkbench => {
                                this.read_exit_notices(None);
                                cx.defer(session_window::request_open)
                            }
                            Event::ExitAfterLaunch => cx.quit(),
                            Event::BackgroundWorkContinues => {
                                let _ = this.window.update(cx, |_, window, cx| {
                                    session_window::notify_background_work(window, cx)
                                });
                            }
                            Event::ServerLaunchChoice(choice) => {
                                let _ = this.window.update(cx, |_, window, cx| choice.show(window, cx));
                            }
                            Event::Waiting(seconds) => {
                                this.launch_feedback.waiting_secs = seconds;
                                this.refresh_launch_controls(cx);
                            }
                            Event::Stage(stage) => {
                                this.launch_feedback.stage = Some(stage);
                                this.launch_message = stage_label(stage).into();
                                this.refresh_launch_controls(cx);
                            }
                            Event::Launch(message) => {
                                this.launch_message = message;
                                this.refresh_launch_controls(cx);
                            }
                            Event::LaunchProblem(problem) => this.queue_problem(*problem),
                            Event::SessionStarted(instance) => {
                                this.music.update(cx, |m, cx| m.session_started(&instance, cx));
                                if this.page == Page::Diagnostics
                                    && let Some(d) = &this.diagnostics
                                {
                                    d.update(cx, |d, cx| {
                                        if d.has_target(&instance) {
                                            d.refresh(cx);
                                        }
                                    });
                                }
                            }
                            Event::GameOpened(result) => match result {
                                Ok(id) => {
                                    this.note_window(Some(id));
                                }
                                Err(error) => {
                                    this.note_window(None);
                                    let _ = this.window.update(cx, |_, w, cx| {
                                        w.push_notification(format!("游戏已打开，但下次可能无法自动选中它。{error}"), cx)
                                    });
                                }
                            },
                            Event::MissingJava(m) => this.accept_missing(*m, cx),
                            Event::GameDone(result) => {
                                cx.defer(session_window::restore);
                                this.launching = false;
                                this.music.update(cx, |m, cx| m.session_finished(cx));
                                if this.page == Page::Diagnostics
                                    && let Some(d) = &this.diagnostics
                                    && let Some(instance) = &this.last_launch
                                {
                                    d.update(cx, |d, cx| {
                                        if d.has_target(instance) {
                                            d.refresh(cx);
                                        }
                                    });
                                }
                                this.launch_message = match result {
                                    Ok(message) => message,
                                    Err(problem) => {
                                        let summary = problem.summary.clone();
                                        this.queue_problem(*problem);
                                        summary
                                    }
                                };
                                this.refresh_launch_controls(cx);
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
        let _library_sub = cx.subscribe(&library_search, |s: &mut Self, _, e, cx| {
            if matches!(e, component::input::InputEvent::Change) {
                s.library_rows.invalidate();
                cx.notify()
            }
        });
        let discovery = cx.new(|cx| {
            player::library::discovery::Discovery::new(service.clone(), files.clone(), window, cx)
        });
        let discovery_events = cx.subscribe(
            &discovery,
            |s: &mut Self, _, change: &player::library::discovery::Changed, cx| {
                use player::library::discovery::Changed;
                match change {
                    Changed::DroppedPrism(id,path) if s.page==Page::Library => {
                        let id=id.clone();
                        let path=path.clone();
                        let view=cx.weak_entity();
                        let window=s.window;
                        cx.defer(move |cx|{
                            let _=window.update(cx,|_,w,cx|{
                                let _=view.update(cx,|s,cx|{
                                    if s.page==Page::Library&&!w.has_active_dialog(cx)&&!w.has_active_sheet(cx){
                                        s.discovery.update(cx,|d,cx|d.review_drop(&id,&path,w,cx));
                                    }
                                });
                            });
                        });
                    }
                    Changed::DroppedPrism(..)=>{}
                    Changed::CopyStarted(id) => {
                        s.observe_new_job(id.clone(), s.page == Page::Library, cx);
                    }
                    Changed::Import => {
                        let win = s.window;
                        let owner = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = win.update(cx, |_, w, cx| owner.update(cx, |s, cx| {
                                if s.page == Page::Library { s.import_pack(w, cx); }
                            }));
                        });
                    }
                    Changed::Registry => s.refresh_player(),
                    Changed::Added => {
                        s.only_favorites = false;
                        let field = s.library_search.clone();
                        let window = s.window;
                        cx.defer(move |cx| {
                            let _ = window.update(cx, |_, w, cx| {
                                field.update(cx, |i, cx| i.set_value("", w, cx))
                            });
                        });
                        s.refresh_player();
                    }
                    Changed::Filter => {}
                }
                s.library_rows.invalidate();
                if s.page == Page::Library {
                    cx.notify();
                }
            },
        );
        let portrait = cx.new(|cx| {
            let mut p = portrait::Portrait::new(service.clone(), runtime.clone(), data.clone(), cx);
            p.bind_window(window, cx);
            p
        });
        let _identity_events = cx
            .subscribe(&portrait, |_, _, _: &portrait::IdentityChanged, cx| {
                cx.notify()
            });
        let theme_events = cx.observe_global::<preferences::Preferences>(|s, cx| {
            view::install_theme(s.page, cx);
            s.home_scene.update(cx, |scene, cx| scene.refresh_default(cx));
            s.manage_resources(false, cx);
            let pref = cx.global::<preferences::Preferences>().catalog;
            if pref != s.source_pref {
                s.source_pref = pref;
                if let Some(res) = &s.resources {
                    res.update(cx, |r, cx| r.reload_source_preference(cx));
                }
            }
        });
        let modules = cx.new(|cx| modules::Modules::new(data.clone(), files.clone(), cx));
        let module_events = [
            cx.observe(&modules, |_, _, cx| cx.notify()),
            cx.subscribe(
                &modules,
                |s: &mut Self, _, event: &modules::Destination, cx| {
                    let dest = *event;
                    let win = s.window;
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = win.update(cx, |_, w, cx| {
                            owner.update(cx, |s, cx| match dest {
                                modules::Destination::Server => s.open_operator(w, cx),
                                modules::Destination::Player => {
                                    if s.page == Page::Operator
                                        && let Some(v) = &s.operator
                                    {
                                        v.update(cx, |_, cx| cx.emit(server::workspace::ToPlayer))
                                    }
                                }
                            })
                        });
                    });
                },
            ),
        ];
        let archives = cx
            .new(|_| player::archive::Archives::new(service.clone(), files.clone(), data.clone()));
        let home_scene = cx.new(|_| home_scene::HomeScene::new(data.clone(), files.clone()));
        let chrome = cx.new(|cx| player_chrome::Panel::new(data.clone(), files.clone(), home_scene.clone(), cx));
        let chrome_updates = cx.subscribe(&chrome, |s: &mut Self, _, _: &player_chrome::Applied, cx| {
            if s.page != Page::Operator {
                if s.chrome.read(cx).hidden_count() == 0 { s.reveal_nav = false; }
                cx.notify();
            }
        });
        let home_layout = cx.new(|_| {
            home_layout::Panel::new(data.clone(), files.clone(), service.clone(), runtime.clone())
        });
        let home_layout_changes = cx.subscribe(&home_layout, |s: &mut Self, _, event: &home_layout::Event, cx| {
            match event {
                home_layout::Event::Changed if s.page == Page::Player => cx.notify(),
                home_layout::Event::SubscriptionNotRefreshed if s.page != Page::Operator => {
                    let window = s.window;
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| {
                            w.push_notification("首页订阅未刷新，已保留上次布局。", cx);
                        });
                    });
                }
                _ => (),
            }
        });
        let music = cx.new(|_| music::Music::new(data.clone(), service.clone(), files.clone()));
        let notices = cx.new(|_| {
            notices::Panel::new(data.clone(), service.clone(), runtime.clone(), files.clone())
        });
        let update_panel = |target,cx:&mut Context<Self>|cx.new(|cx|releases::Panel::new(
            data.clone(),service.clone(),files.clone(),modules.downgrade(),window.window_handle(),target,cx));
        let launcher=update_panel(ylmcl_desktop_host::distribution::Target::Launcher,cx);
        let suite=update_panel(ylmcl_desktop_host::distribution::Target::Suite,cx);
        notices.update(cx,|p,_|p.official=Some(launcher));
        modules.update(cx,|m,_|m.official=Some(suite));
        let notice_events = cx.subscribe(&notices, |s: &mut Self, _, notices::Fresh(message), cx| {
            let window = s.window;
            let message = message.clone();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| w.push_notification(message, cx));
            });
        });
        let home_scene_updates = cx.observe(&home_scene, |_, _, cx| cx.notify());
        let mut this = Self {
            settings,
            settings_page: None,
            modules,
            _module_events: module_events,
            _identity_events,
            _theme_events: theme_events,
            retention: Default::default(),
            appearance_sub: None,
            focus_fallback: None,
            portrait,
            sidebar_poster: None,
            portrait_trigger: cx.focus_handle(),
            identity_trigger: cx.focus_handle(),
            window: window.window_handle(),
            search,
            shelf_search_open: false,
            _search_events,
            service,
            files,
            runtime,
            data,
            send,
            page: Page::Player,
            browse_return: Page::Player,
            browse_focus: None,
            browse_scroll: point(px(0.), px(0.)),
            scroll: ScrollHandle::new(),
            shelf: None,
            selected_at: None,
            accounts_epoch: 0,
            registry_epoch: 0,
            account_overlay: false,
            account_trigger: cx.focus_handle(),
            library_search,
            library_rows: player::library::Rows::new(cx),
            _library_sub,
            discovery,
            _discovery_events: discovery_events,
            only_favorites: false,
            compact_library: None,
            resources: None,
            resource_art: player::resources::items(),
            center_scope: None,
            source_pref: cx.global::<preferences::Preferences>().catalog,
            manager: None,
            archives,
            home_scene,
            chrome,
            _chrome_updates: chrome_updates,
            reveal_nav: false,
            player_focus: cx.focus_handle(),
            home_layout,
            _home_layout_changes: home_layout_changes,
            music,
            notices,
            _notice_events: notice_events,
            _home_scene_updates: home_scene_updates,
            manage_from: Page::Player,
            return_focus: None,
            manage_scroll: point(px(0.), px(0.)),
            catalog: None,
            java: None,
            diagnostics: None,
            trail: Default::default(),
            catalog_sub: None,
            transfers: None,
            badge: Default::default(),
            _badge_watch: badge_watch,
            transfers_sub: None,
            home_selection: Default::default(),
            starting_install: false,
            operator: None,
            operator_sub: None,
            operator_join_sub: None,
            player_busy: false,
            launching: false,
            missing_java: None,
            last_attempt: None,
            last_launch: None,
            launch_message: String::new(),
            launch_feedback: Default::default(),
            player_note: String::new(),
            intake: Default::default(),
            grass: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../frontend/src/assets/covers/Grass.png").to_vec(),
            )),
        };
        this.bind_window_observers(window, cx);
        this
    }

    // Renames publish a new set of labels directly, without a disk rescan.
    fn sync_shelf_views(&self, shelf: &player::Shelf, rows_changed: bool, cx: &mut Context<Self>) {
        if let Some(j) = &self.java {
            j.update(cx, |j, cx| j.update_rows(shelf.rows.clone(), cx));
        }
        if let Some(diag) = &self.diagnostics {
            let default = shelf.current().map(|r| r.instance.id.clone());
            diag.update(cx, |d, cx| {
                d.update_rows(shelf.rows.clone(), shelf.issues.clone(), default, cx)
            })
        }
        if self.page == Page::Transfers
            && let Some(transfers) = &self.transfers
            && rows_changed
        {
            transfers.update(cx, |t, cx| {
                t.game_names(shelf);
                cx.notify()
            });
        }
        if let Some(resources) = &self.resources {
            resources.update(cx, |r, cx| r.refresh_browse_context(shelf, cx));
        }
    }

    fn start(&mut self, start_operator: bool, window: &mut Window, cx: &mut Context<Self>) {
        if start_operator {
            self.open_operator(window, cx)
        } else {
            self.home_scene.update(cx, |s, cx| s.set_home_visible(true, cx));
            self.chrome.update(cx, |s, cx| s.load_if_needed(cx));
            self.player_focus.focus(window, cx);
            self.home_layout.update(cx, |s, cx| s.player_mode(true, cx));
            self.music.update(cx, |s, cx| s.player_mode(true, cx));
            self.notices.update(cx, |s, cx| s.player_mode(true, cx));
            self.discovery.update(cx, |d, cx| d.bootstrap(cx));
            self.refresh_player()
        }
    }

    fn bind_window_observers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.appearance_sub = Some(cx.observe_window_appearance(w, |s, _, cx| {
            if cx.global::<preferences::Preferences>().color == preferences::ColorMode::System {
                view::install_theme(s.page, cx)
            }
        }));
        self.focus_fallback = Some(cx.on_focus_lost(w, |s, w, cx| {
            if s.page == Page::Operator || !s.player_focus.is_rendered(w)
                || w.has_active_dialog(cx) || w.has_active_sheet(cx)
            {
                return;
            }
            // Page changes can unmount the last focused input. Preserve the
            // nearest remaining owner, otherwise restore workspace actions.
            w.focus_lost_restore_target(cx)
                .filter(|target| s.player_focus.contains(target, w))
                .unwrap_or_else(|| s.player_focus.clone())
                .focus(w, cx);
        }));
    }
    fn home(&mut self, cx: &mut Context<Self>) {
        self.before_page(Page::Player, cx);
        self.set_page(Page::Player, cx);
        self.refresh_player();
        cx.notify()
    }

    pub(crate) fn set_page(&mut self, next: Page, cx: &mut Context<Self>) {
        if self.page != next {
            // An exit belongs to the old route, regardless of whether the
            // transition came from a toolbar, a history visit or an engine receipt.
            match self.page {
                Page::Library => self.library_rows.clear_locator(),
                Page::Manage if next != Page::Operator => {
                    if self.manager.as_ref().is_some_and(|m| m.read(cx).can_bookmark(cx)) {
                        self.manager = None;
                    }
                }
                Page::Resources => {
                    if let Some(resources) = &self.resources {
                        resources.update(cx, |r, cx| r.park_catalogue(cx));
                    }
                }
                Page::Java => {
                    if let Some(j) = &self.java {
                        j.update(cx, |s, cx| s.leave(cx));
                    }
                }
                Page::Transfers => {
                    if let Some(t) = &self.transfers {
                        t.update(cx, |s, _| s.park());
                    }
                }
                Page::Catalog => {
                    if let Some(c) = &self.catalog {
                        c.update(cx, |s, cx| s.leave(cx));
                    }
                }
                Page::Settings => {
                    if let Some(s) = &self.settings_page {
                        s.update(cx, |s, cx| s.leave(cx));
                    }
                }
                Page::Operator => {
                    if let Some(op) = &self.operator {
                        op.update(cx, |s, cx| s.leave(cx));
                    }
                }
                _ => {}
            }
            if (self.page == Page::Operator) != (next == Page::Operator) {
                view::install_theme(next, cx);
                let handle = self.window;
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, w, _| {
                        w.set_window_title(session_window::title(next == Page::Operator));
                    });
                });
            }
            if next == Page::Transfers {
                if let (Some(view), Some(shelf)) = (&self.transfers, &self.shelf) {
                    view.update(cx, |t, _| t.game_names(shelf));
                }
                let handle = self.window;
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, w, cx| transfers::clear_download_notice(w, cx));
                });
            }
            self.page = next;
            self.selected_at = None;
            self.portrait.update(cx, |p, cx| {
                p.set_visible(next.has_portrait() && !self.account_overlay, cx)
            });
            self.manage_resources(false, cx);
            self.intake.reset();
            self.home_scene.update(cx, |s, cx| s.set_home_visible(next == Page::Player, cx));
            self.home_layout.update(cx, |s, cx| s.player_mode(next != Page::Operator, cx));
            self.music.update(cx, |m, cx| m.player_mode(next != Page::Operator, cx));
            self.notices.update(cx, |s, cx| s.player_mode(next != Page::Operator, cx));
            if next != Page::Operator {
                self.chrome.update(cx, |s, cx| s.load_if_needed(cx));
            }
        }
    }
    fn open_transfers(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.before_page(Page::Transfers, cx);
        if self.transfers.is_none() {
            let t = cx.new(|_| {
                transfers::Transfers::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.scroll.clone(),
                )
            });
            self.transfers_sub = Some(cx.subscribe(&t, |s, source, e: &transfers::TaskNav, cx| {
                if let transfers::TaskNav::Retired(id) = e {
                    s.trail.forget_task(id);
                    s.sync_resource_receipt(id, None, cx);
                    return;
                }
                if let transfers::TaskNav::ResourceRetry(id, attempt) = e {
                    s.sync_resource_receipt(id, Some(attempt), cx);
                    return;
                }
                if let transfers::TaskNav::Observe(id) = e {
                    s.observe_new_job(id.clone(), false, cx);
                    return;
                }
                let from = source.read(cx).selected_id();
                let e = e.clone();
                let win = s.window;
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = win.update(cx, |_, w, cx| {
                        owner.update(cx, |s, cx| {
                            use transfers::TaskNav::*;
                            if s.page != Page::Transfers
                                || s.transfers.as_ref().and_then(|t| t.read(cx).selected_id())
                                    != from
                            {
                                return;
                            }
                            if let Library(id) | Manage(id, _) | Inherit(id) = &e
                                && !s.shelf.as_ref().is_some_and(|shelf| {
                                    shelf.rows.iter().any(|r| r.instance.id == *id)
                                })
                            {
                                if let Some(t) = &s.transfers {
                                    t.update(cx, |t, cx| t.await_game(e, cx));
                                    s.refresh_player();
                                }
                                return;
                            }
                            match e {
                                Observe(_) | Retired(_) | ResourceRetry(..) => unreachable!(),
                                Return => s.return_from_tasks(w, cx),
                                Library(id) => {
                                    s.only_favorites = false;
                                    s.discovery.update(cx, |d, cx| d.return_to_games(w, cx));
                                    s.open_library(w, cx);
                                    s.library_rows.reveal(id.clone(), cx);
                                    s.restore_library_focus(id, w, cx);
                                }
                                Game => s.open_catalog(w, cx),
                                Import(path) => s.open_import(path, w, cx),
                                Manage(id, mods) => s.manage(&id, mods, w, cx),
                                Diagnostics(id) => s.open_diagnostics(Some(id), w, cx),
                                Inherit(id) => s.inherit_keys(&id, w, cx),
                                Launch(id) => s.launch_from_task(id, w, cx),
                            }
                            cx.notify()
                        })
                    });
                });
            }));
            self.transfers = Some(t);
        }
        if self.page != Page::Transfers {
            self.browse_return = self.page;
            self.browse_scroll = self.scroll.offset();
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        self.set_page(Page::Transfers, cx);
        self.transfers
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.open(id, cx));
        cx.notify()
    }
    /// Resume a parked view without dispatching a new navigation or
    /// replaying the command that originally opened it.
    fn resume_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.page {
            Page::Operator => {
                if let Some(view) = &self.operator {
                    view.update(cx, |v, cx| v.enter(w, cx));
                }
            }
            Page::Transfers => {
                if let Some(view) = &self.transfers
                {
                    view.update(cx, |v, cx| v.resume(cx));
                }
            }
            Page::Java => self.open_java(w, cx),
            Page::Catalog => {
                if let Some(view) = &self.catalog {
                    view.update(cx, |v, cx| v.enter(w, cx));
                }
            }
            Page::Diagnostics => {
                if let Some(view) = &self.diagnostics {
                    view.update(cx, |v, cx| v.refresh(cx));
                }
            }
            _ => {}
        }
    }
    fn return_from_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let focus = self.browse_focus.take();
        if self.return_to_visit(self.browse_return, w, cx) {
            if let Some(f) = focus {
                w.on_next_frame(move |w, cx| f.focus(w, cx))
            }
            return;
        }
        self.browse_focus = focus;
        self.set_page(self.browse_return, cx);
        self.resume_page(w, cx);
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
        let from = self.page;
        let svc = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn_blocking(move || {
            // Only a user-initiated installation (not diagnostics/repair)
            // consults cold history. The task page still owns confirmation.
            let resume = if matches!(from,Page::Player|Page::Library|Page::Diagnostics)
                && svc.instance(&id).is_ok_and(|i|!i.installed) {
                svc.interrupted_instance_install(&id)
            } else { None };
            let result = match resume {
                Some(job) => Ok(job),
                None => svc.start_instance_install(&id).map(|r|r.job_id).map_err(|e|e.message),
            };
            let _ = send.send(Event::InstallStarted(from, id, result));
        });
        cx.notify()
    }
    fn open_catalog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.page, Page::Catalog | Page::Resources) {
            self.center_scope = None;
        }
        self.before_page(Page::Catalog, cx);
        if self.catalog.is_none() {
            let catalog = cx.new(|cx| {
                catalog::Catalog::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.data.clone(),
                    w,
                    cx,
                )
            });
            self.catalog_sub = Some(cx.subscribe(
                &catalog,
                |s, _, e: &catalog::CatalogEvent, cx| {
                    match e {
                        catalog::CatalogEvent::Open(id) => {
                            s.before_page(Page::Player, cx);
                            s.set_page(Page::Player, cx);
                            s.preview_game(id.clone())
                        }
                        catalog::CatalogEvent::ManualCreated => {
                            s.before_page(Page::Library, cx);
                            s.set_page(Page::Library, cx);
                            s.library_rows.start();
                            let panel = s.discovery.clone();
                            let win = s.window;
                            cx.defer(move |cx| {
                                let _ = win.update(cx, |_, w, cx| {
                                    panel.update(cx, |p, cx| {
                                        p.select_source("managed".into(), w, cx)
                                    })
                                });
                            });
                            s.refresh_player();
                            s.read_pools(cx);
                        }
                        catalog::CatalogEvent::Changed => s.refresh_player(),
                        catalog::CatalogEvent::Job(job) => {
                            s.observe_new_job(job.clone(), s.page == Page::Catalog, cx)
                        }
                    }
                    cx.notify()
                },
            ));
            self.catalog = Some(catalog);
        }
        self.set_page(Page::Catalog, cx);
        self.catalog
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.enter(w, cx));
        cx.notify()
    }
    fn open_operator(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel)=self.modules.read(cx).official.clone(){panel.update(cx,|s,cx|s.discover(cx));}
        self.before_page(Page::Operator, cx);
        if self.operator.is_none() {
            let view = cx.new(|cx| {
                server::workspace::Workspace::new(
                    self.data.clone(),
                    self.service.clone(),
                    self.runtime.clone(),
                    self.modules.clone(),
                    w,
                    cx,
                )
            });
            self.operator_sub = Some(cx.subscribe(
                &view,
                |s, _, _: &server::workspace::ToPlayer, cx| {
                    let win = s.window;
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = win.update(cx, |_, w, cx| {
                            let _ = owner.update(cx, |s, cx| s.resume_player(w, cx));
                        });
                    });
                },
            ));
            self.operator_join_sub = Some(cx.subscribe(
                &view,
                |s, view, event: &server::JoinClient, cx| {
                    let target = event.target.clone();
                    let instance = event.instance.clone();
                    let workspace = view.downgrade();
                    let window = s.window;
                    let owner = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| {
                            if !workspace.upgrade().is_some_and(|v| v.read(cx).accepts_client_join(&target)) {
                                return;
                            }
                            let _ = owner.update(cx, |s, cx| {
                                if s.page == Page::Operator { s.launch_from_server(instance, target, w, cx); }
                            });
                        });
                    });
                },
            ));
            self.operator = Some(view);
        }
        self.set_page(Page::Operator, cx);
        self.resume_page(w, cx);
        cx.notify()
    }
    fn launch(&mut self, id: String, policy: LaunchWindow, w: &Window) {
        let _ = self.dispatch_launch(id, policy, w);
    }

    fn dispatch_launch(&mut self, id: String, policy: LaunchWindow, w: &Window) -> Option<String> {
        self.dispatch_once(id, policy, Default::default(), w)
    }
    fn dispatch_once(
        &mut self,
        id: String,
        policy: LaunchWindow,
        once: launch_java::Once,
        w: &Window,
    ) -> Option<String> {
        if self.launching || self.player_busy {
            return None;
        }
        let account = match self.shelf.as_ref().and_then(|s| s.accounts.as_ref().ok()) {
            Some(accounts) => accounts.selected_account_id.clone(),
            None => {
                self.player_note = "无法确认启动身份，请刷新账号状态。".into();
                let _ = self.send.send(Event::LaunchProblem(Box::new(
                    launch_feedback::Problem::startup(id, self.player_note.clone()),
                )));
                return None;
            }
        };
        self.dispatch_with_options(id, policy, account, None, w, once)
    }

    fn dispatch_prepared_launch(
        &mut self,
        id: String,
        policy: LaunchWindow,
        account: Option<String>,
        join: Option<server::JoinTarget>,
        w: &Window,
    ) -> Option<String> {
        self.dispatch_with_options(id, policy, account, join, w, Default::default())
    }
    fn dispatch_with_options(
        &mut self,
        id: String,
        policy: LaunchWindow,
        account: Option<String>,
        join: Option<server::JoinTarget>,
        w: &Window,
        once: launch_java::Once,
    ) -> Option<String> {
        if self.launching || self.player_busy {
            return None;
        }
        let viewport = w.viewport_size();
        let scale = w.scale_factor();
        let size = (
            (f32::from(viewport.width) * scale).round() as u32,
            (f32::from(viewport.height) * scale).round() as u32,
        );
        let attempt = uuid::Uuid::new_v4().to_string();
        self.start_intent(
            launch_java::Intent {
                once,
                instance: id,
                account,
                attempt: attempt.clone(),
                policy,
                size,
                join,
                resume_missing_java: false,
            },
            launch_java::Mode::Check,
        );
        Some(attempt)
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
    data: PathBuf,
    intent: launch_java::Intent,
    mode: launch_java::Mode,
    send: &UnboundedSender<Event>,
) -> Result<launch_java::Finish, String> {
    use launch_java::{Finish, Mode};
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some(policy) = server::launch_choice::resolve(data, intent.policy, |choice| {
        let _ = send.send(Event::ServerLaunchChoice(choice));
    }).await else {
        return Ok(Finish::Ended("已取消本次启动。".into()));
    };
    let mut notice_started = None;
    if cfg!(windows) && policy != LaunchWindow::KeepOpen && service.background_work_is_running() {
        let _ = send.send(Event::BackgroundWorkContinues);
        notice_started = Some(std::time::Instant::now());
    }
    let (settled, mut finished) = tokio::sync::oneshot::channel();
    let (exit_tx, exit_rx) = tokio::sync::oneshot::channel();
    let at_java_stage = AtomicBool::new(false);
    let observe = |stage| {
        at_java_stage.store(
            matches!(stage, LaunchStage::SelectingJava | LaunchStage::DownloadingJava),
            Ordering::Relaxed,
        );
        let _ = send.send(Event::Stage(stage));
    };
    let mut request = LaunchRequest::for_instance(intent.instance.clone());
    request.java = intent.once.java.clone();
    request.memory_mb = intent.once.memory;
    request.account_id = intent.account.clone();
    request.attempt_id = Some(intent.attempt.clone());
    request.launcher_size = Some(intent.size);
    request.resume_missing_java = intent.resume_missing_java;
    let mut check: Option<ylmcl_app::BeforeGameSpawn> = None;
    if let Some(target) = &intent.join {
        let _ = send.send(Event::Launch("正在核对本机服务器与客户端…".into()));
        request.local_server_port = Some(target.resolve(service.clone(), intent.instance.clone()).await?);
        let target = target.clone();
        let app = service.clone();
        let client = intent.instance.clone();
        check = Some(Box::new(move || target.recheck(&app, &client)));
    }
    let download = matches!(mode, Mode::Download);
    let force = if let Mode::Force(p) = &mode {
        Some(p.clone())
    } else {
        None
    };
    let report = match service
        .launch_desktop_session_checked(request, download, force, ylmcl_app::DesktopSessionControl {
            finished: settled,
            exit: Some(exit_rx),
            capture_console: !cfg!(windows) || policy != LaunchWindow::ExitWhenReady,
        }, check, &observe)
        .await
    {
        Ok(r) => r,
        Err(e)
            if e.code == ylmcl_contract::ErrorCode::JavaNotFound
                || (!matches!(mode, Mode::Check) && at_java_stage.load(Ordering::Relaxed)) =>
        {
            let (inventory, status) = tokio::try_join!(
                service.java_inventory(false),
                service.instance_java_statuses(Some(intent.instance.clone()))
            )
            .map_err(|e| e.message)?;
            return Ok(Finish::Missing(Box::new(launch_java::Missing {
                intent,
                may_resume_attempt: e.code == ylmcl_contract::ErrorCode::JavaNotFound,
                message: e.message,
                status: status.into_iter().next(),
                runtimes: inventory
                    .runtimes
                    .into_iter()
                    .filter(|r| r.available && r.architecture.is_some() && !r.early_access)
                    .collect(),
            })));
        }
        Err(e) => return Err(e.message),
    };
    if report.state != LaunchState::ProcessStarted {
        return launch_feedback::settled(finished.await, true);
    }
    let _ = send.send(Event::SessionStarted(intent.instance.clone()));
    let observed = |stage| {
        if let (Some(id), Some(session)) = (&report.instance_id, &report.session_id)
            && let Err(e) = service.record_window_observation(id, session, stage)
        {
            ylmcl_storage::diagnostic!("could not record window observation: {}", e.message);
        }
        observe(stage);
    };
    #[cfg(windows)]
    {
        observed(LaunchStage::WaitingForWindow);
        let mut consecutive = 0;
        let started = std::time::Instant::now();
        let mut slow = false;
        let mut displayed = 0;
        loop {
            tokio::select! {biased;
                ended = &mut finished => {
                    observed(LaunchStage::ExitedBeforeWindow);
                    return launch_feedback::settled(ended, true);
                },
                _=tokio::time::sleep(Duration::from_millis(if consecutive > 0 {250} else if slow {1000} else {150}))=>{
                    if ylmcl_desktop_host::game_window_visible(report.pid){consecutive+=1}else{consecutive=0}
                    if consecutive>=2{break}
                    let seconds = started.elapsed().as_secs();
                    if !slow && seconds >= 20 {
                        slow = true;
                        observed(LaunchStage::WindowSlow);
                    }
                    if seconds != displayed {
                        displayed = seconds;
                        let _ = send.send(Event::Waiting(seconds));
                    }
                }
            }
        }
        observed(LaunchStage::WindowReady);
        player::selection::remember_opened(
            &service, &intent.instance, report.instance_id.as_deref(), LaunchStage::WindowReady, send,
        ).await;
        if policy != LaunchWindow::KeepOpen {
            if notice_started.is_none() && service.background_work_is_running() {
                let _ = send.send(Event::BackgroundWorkContinues);
                notice_started = Some(std::time::Instant::now());
            }
            if let Some(started) = notice_started {
                let remaining = Duration::from_millis(1400).saturating_sub(started.elapsed());
                tokio::select! { biased;
                    result = &mut finished => {
                        return launch_feedback::settled(result, false);
                    }
                    _ = tokio::time::sleep(remaining) => {}
                }
            }
            let (park, parked) = tokio::sync::oneshot::channel();
            let (reopen, reopened) = tokio::sync::oneshot::channel();
            let parked = if send.send(Event::Visible(report.pid, park, reopen)).is_ok() {
                parked.await.unwrap_or(false)
            } else { false };
            if parked {
                return finish_parked_game(&service, policy, finished, exit_tx, reopened).await;
            }
        }
    }
    #[cfg(not(windows))]
    {
        observed(LaunchStage::WindowDetectionUnavailable);

    }
    launch_feedback::settled(finished.await, false)
}

#[cfg(windows)]
async fn finish_parked_game(
    service: &AppService,
    policy: LaunchWindow,
    mut finished: tokio::sync::oneshot::Receiver<ylmcl_contract::SessionReport>,
    exit: tokio::sync::oneshot::Sender<ylmcl_app::SessionExit>,
    mut reopened: tokio::sync::oneshot::Receiver<()>,
) -> Result<launch_java::Finish, String> {
    use launch_java::Finish;

    let restore = policy == LaunchWindow::RestoreAfterGame;
    let idle = service.wait_for_idle_exit();
    tokio::pin!(idle);
    let permit = tokio::select! { biased;
        result = &mut finished => {
            let end = launch_feedback::settled(result, false)?;
            if restore || matches!(end,Finish::Problem(_)) { return Ok(end); }
            let permit = tokio::select! {
                biased;
                Ok(()) = &mut reopened => return Ok(end),
                permit = &mut idle => permit.map_err(|error| error.message)?,
            };
            permit.commit();
            return Ok(Finish::Quit);
        }
        Ok(()) = &mut reopened => {
            return launch_feedback::settled(finished.await, false);
        }
        permit = &mut idle => permit.map_err(|error| error.message)?,
    };
    drop(reopened);
    let (reply, result) = tokio::sync::oneshot::channel();
    let adopted = if exit.send(ylmcl_app::SessionExit { restore, reply }).is_ok() {
        result.await.ok().transpose().map_err(|error| error.message)?.unwrap_or(false)
    } else { false };
    if adopted {
        permit.commit();
        return Ok(Finish::Quit);
    }
    // A game that exits before the supervisor commits belongs to the old
    // monitor. Keep the live view, not a second copy of the whole application.
    if !restore {
        let end = launch_feedback::settled(finished.await, false)?;
        if matches!(end,Finish::Problem(_)) { return Ok(end); }
        permit.commit();
        return Ok(Finish::Quit);
    }
    drop(permit);
    launch_feedback::settled(finished.await, false)
}

/// The real desktop root and its startup path. Developer automation only
/// changes the window options and supplies a fresh profile and local sources.
struct Workbench {
    data: PathBuf,
    service: Arc<AppService>,
    handle: tokio::runtime::Handle,
    settings: preferences::Panel,
    prefs: preferences::Preferences,
}

impl Workbench {
    fn new(data: PathBuf, service: Arc<AppService>, handle: tokio::runtime::Handle) -> Self {
        let (settings, prefs) = preferences::Panel::load(data.clone(), handle.clone());
        Self {
            data,
            service,
            handle,
            settings,
            prefs,
        }
    }

    fn open(
        self,
        start_operator: bool,
        configure: impl FnOnce(&mut WindowOptions),
        cx: &mut App,
    ) -> gpui_kit::Result<(AnyWindowHandle, Entity<Desktop>)> {
        let Self {
            data,
            service,
            handle,
            settings,
            prefs,
        } = self;
        init(cx);
        navigation::init(cx);
        cx.set_global(prefs);
        preferences::apply_motion(cx);
        let settings = cx.new(|_| settings);
        cx.set_global(preferences::PreferenceOwner(settings.clone()));
        session_window::init(cx);
        view::install_theme(Page::Player, cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let mut options = session_window::options(WindowBounds::Windowed(bounds), start_operator);
        configure(&mut options);
        open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                let files = file_work::FileWork::Tokio(handle.clone());
                let mut desktop = Desktop::new(data, service, handle, settings, files, window, cx);
                desktop.start(start_operator, window, cx);
                desktop
            })
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(windows,debug_assertions,feature="ui-replay"))]
    if option_env!("YLMCL_QA_RELEASE_PORT").is_some() && std::env::args().nth(1).as_deref()==Some("--qa-release") {
        return release_qa::run().map_err(Into::into)
    }
    #[cfg(all(windows, feature = "ui-replay"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--ui-replay")) {
        replay::run(std::env::args_os().skip(2))?;
        return Ok(());
    }
    // A marked preview can only open the isolated directory beside its exe.
    // Nothing falls back to the user's existing launcher profile.
    let recovery = std::env::args_os().nth(1).is_some_and(|arg| arg == "--recover-launcher");
    let entry::Startup { data, mode, preview } =
        entry::startup(std::env::args_os().skip(if recovery {2} else {1}), &std::env::current_exe()?)?;
    if recovery && mode != entry::Mode::Player {
        return Err("恢复入口仅适用于玩家工作台。".into());
    }
    if matches!(mode, entry::Mode::Instance(_)) {
        let metadata = std::fs::metadata(&data)
            .map_err(|e| format!("无法读取脚本引用的资料目录 {}：{e}", data.display()))?;
        if !metadata.is_dir() {
            return Err(format!("脚本引用的路径不是资料目录：{}", data.display()).into());
        }
    } else {
        std::fs::create_dir_all(&data)?;
    }
    let args=if std::env::args_os().len()==1 {
        vec!["--data-dir".into(),data.clone().into_os_string()]
    }else{std::env::args_os().skip(1).collect()};
    use ylmcl_desktop_host::distribution::{start,Startup};
    let startup = if recovery {
        ylmcl_desktop_host::distribution::recover_entry(&data,env!("CARGO_PKG_VERSION"))?
    } else {
        start(&data,env!("CARGO_PKG_VERSION"),matches!(mode,entry::Mode::Player|entry::Mode::Operator),
            matches!(mode,entry::Mode::Instance(_)),args)?
    };
    let session=match startup {
        Startup::Forwarded(code)=>std::process::exit(code),
        Startup::Local(session)=>std::rc::Rc::new(std::cell::RefCell::new(session)),
    };
    let activation=session.clone();
    // Gate by profile, not executable name. Scripts remain independent;
    // a supervisor will not create a duplicate interactive workbench.
    #[cfg(windows)]
    let wake = if matches!(mode, entry::Mode::Instance(_)) {
        None
    } else {
        Some(ylmcl_session::ProfileWake::open(&data)?)
    };
    let _workbench_lease = if matches!(mode, entry::Mode::Instance(_)) { None } else {
        match ylmcl_storage::FileLease::try_acquire(&data.join("native-desktop/workbench.lease"), false)? {
            Some(lease) => Some(lease),
            None => {
                #[cfg(windows)]
                if !matches!(&mode, entry::Mode::Restore(id) if !ylmcl_session::ExitNotice::exists(&data,id)) {
                    wake.as_ref().expect("interactive profile").request()?;
                }
                return Ok(());
            }
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()?;
    let runtime_entered = runtime.enter();
    let service = Arc::new(
        AppService::new(entry::profile_app_config(&data))
        .map_err(|e| e.message)?,
    );
    let restored = if let entry::Mode::Restore(id) = &mode { Some(id.clone()) } else { None };
    let start_operator = match mode {
        entry::Mode::Instance(id) => {
            let result = runtime.block_on(ylmcl_desktop_host::launch_script::launch_instance(
                &service, id,
            ));
            let report = result?;
            println!(
                "YLMCL：{}（PID {}）已退出，退出码 {}。",
                report.version, report.pid, report.code
            );
            // Drop the runtime before preserving the JVM's actual exit code.
            drop(service);
            drop(runtime_entered);
            drop(runtime);
            std::process::exit(report.code);
        }
        entry::Mode::Player | entry::Mode::Restore(_) => false,
        entry::Mode::Operator => true,
    };
    let shutdown_service = service.clone();
    let workbench = Workbench::new(data, service, runtime.handle().clone());
    application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(art::Art)
        .run(move |cx| {
            if preview {
                cx.set_global(player::library::discovery::IsolatedPreview);
            }
            let (_, view) = workbench
                .open(start_operator, |_| {}, cx)
                .expect("创建原生工作台");
            if let Some(id) = restored {
                view.read(cx).read_exit_notices(Some(id));
            }
            if activation.borrow_mut().ready().is_err() {
                cx.quit();
                return;
            }
            #[cfg(windows)]
            if let Some(wake) = wake {
                session_window::listen_for_open(cx, wake, view.read(cx).send.clone());
            }
            cx.activate(true);
        });
    // Only an actual application exit reaches this point. Parking the window
    // for a game leaves transfers and session supervision running.
    runtime.block_on(shutdown_service.shutdown());
    Ok(())
}
