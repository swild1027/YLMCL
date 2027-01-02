pub(crate) mod maintenance;
mod presentation;
mod worlds;

use super::super::{Desktop, Event, Page};
use crate::{
    home_scene::HomeScene,
    player::{Row, subtitle},
    ui,
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, WindowExt,
        button::{Button, ButtonVariants},
        input::{Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::sync::Arc;
use tokio::runtime::Handle;
use ylmcl_app::AppService;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Overview,
    Settings,
    Mods,
    Worlds,
    Archive,
}
pub(crate) struct Manage {
    row: Row,
    back_focus: FocusHandle,
    scroll: ScrollHandle,
    service: Arc<AppService>,
    runtime: Handle,
    files: crate::file_work::FileWork,
    tab: Section,
    repair_first: bool,
    worlds: Option<Entity<worlds::Panel>>,
    archive: Option<Entity<super::archive::Panel>>,
    archives: Entity<super::archive::Archives>,
    launch: Option<Entity<crate::settings::Editor>>,
    java_saved: Option<Subscription>,
    launch_saved: Option<Subscription>,
    policy: Option<Entity<crate::java::policy::Policy>>,
    login: Option<Entity<crate::accounts::policy::Policy>>,
    mods: Option<Entity<super::mods::ModDesk>>,
    mod_nav: Option<Subscription>,
    presentation: Entity<presentation::Presentation>,
    _presentation_saved: Subscription,
    description: Option<String>,
    data: std::path::PathBuf,
    error: Option<String>,
    owner: WeakEntity<Desktop>,
    landscape: Entity<HomeScene>,
    _landscape_changed: Subscription,
}

pub(crate) struct ManageBookmark {
    row: Row,
    description: Option<String>,
    error: Option<String>,
    presentation: presentation::Bookmark,
}

impl ManageBookmark {
    pub(crate) fn instance_id(&self) -> &str {
        &self.row.instance.id
    }
}

impl Desktop {
    /// Enter the existing overview with its file check in reach. This never
    /// starts a repair, changes the selected game, or persists a layout.
    pub(crate) fn inspect_missing_files(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.shelf.as_ref().is_some_and(|s| s.rows.iter().any(|r| r.instance.id == id)) {
            return;
        }
        self.manage(id, false, w, cx);
        if let Some(view) = &self.manager {
            view.update(cx, |m, cx| {
                m.repair_first = true;
                cx.notify();
            });
        }
    }

    fn can_launch_managed(&self, id: &str) -> bool {
        !self.game_launch.active()
            && !self.removing(id)
            && !self.starting_install
            && !self.home_selection.is_reading()
            && self.badge.installation(id).is_none()
            && self.shelf.as_ref().is_some_and(|library| {
                library.rows.iter().any(|r| r.instance.id == id && r.instance.installed)
            })
    }

    pub(crate) fn manage_saves(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.manage(id, false, w, cx);
        if let Some(view) = self.manager.as_ref().filter(|m| m.read(cx).instance_id() == id) {
            view.update(cx, |m, cx| m.show_worlds(w, cx));
        }
    }
    pub(crate) fn manage(&mut self, id: &str, mods: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.removing(id) {
            w.push_notification("这份游戏正在删除，进度可在游戏库查看。",cx);
            return;
        }
        let Some(row) = self
            .shelf
            .as_ref()
            .and_then(|s| s.rows.iter().find(|r| r.instance.id == id))
            .cloned()
        else {
            return;
        };
        self.before_page(Page::Manage, cx);
        self.return_focus = w.focused(cx);
        self.manage_scroll = self.scroll.offset();
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.manage_from = self.page;
        self.manager = Some(self.mount_manager(row, mods, None, w, cx));
        self.set_page(Page::Manage, cx);
        if let Some(editor) = &self.manager {
            let back = editor.read(cx).back_focus.clone();
            back.focus(w, cx);
        }
        cx.notify()
    }

    pub(crate) fn restore_manager(
        &self,
        bookmark: ManageBookmark,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Manage> {
        let ManageBookmark {
            row,
            description,
            error,
            presentation,
        } = bookmark;
        self.mount_manager(row, false, Some((description, error, presentation)), w, cx)
    }

    fn mount_manager(
        &self,
        row: Row,
        open_mods: bool,
        bookmark: Option<(Option<String>, Option<String>, presentation::Bookmark)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Manage> {
        let archives = self.archives.clone();
        let scroll = self.scroll.clone();
        let owner = cx.weak_entity();
        let landscape = self.home_scene.clone();
        landscape.update(cx, |s, cx| s.ensure_loaded(cx));
        let service = self.service.clone();
        let data = self.data.clone();
        let runtime = self.runtime.clone();
        let files = self.files.clone();
        cx.new(|cx| {
            let (description, error, presentation) = match bookmark {
                Some((description, error, state)) => (
                    description,
                    error,
                    cx.new(|cx| {
                        presentation::Presentation::restore(
                            state,
                            service.clone(),
                            files.clone(),
                            w,
                            cx,
                        )
                    }),
                ),
                None => (
                    None,
                    None,
                    cx.new(|cx| {
                        presentation::Presentation::new(
                            service.clone(),
                            files.clone(),
                            row.instance.clone(),
                            w,
                            cx,
                        )
                    }),
                ),
            };
            let presentation_saved = cx.subscribe(&presentation, |m: &mut Manage, _, event, cx| {
                m.presentation_changed(event, cx)
            });
            let landscape_changed = cx.observe(&landscape, |_: &mut Manage, _, cx| cx.notify());
            let mut m = Manage {
                row,
                back_focus: cx.focus_handle(),
                scroll,
                service,
                runtime,
                files,
                repair_first: false,
                tab: if open_mods {
                    Section::Mods
                } else {
                    Section::Overview
                },
                launch: None,
                java_saved: None,
                launch_saved: None,
                worlds: None,
                archive: None,
                archives,
                policy: None,
                login: None,
                mods: None,
                mod_nav: None,
                presentation,
                _presentation_saved: presentation_saved,
                description,
                data,
                error,
                owner,
                landscape,
                _landscape_changed: landscape_changed,
            };
            if open_mods {
                m.show_mods(w, cx)
            }
            m
        })
    }
    fn return_from_instance(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let focus = self.return_focus.take();
        if self.return_to_visit(self.manage_from, w, cx) {
            // Library history owns its logical anchor and restores focus by ID.
            if self.page != Page::Library
                && let Some(f) = focus
            {
                w.on_next_frame(move |w, cx| f.focus(w, cx));
            }
            return;
        }
        self.set_page(self.manage_from, cx);
        match self.page {
            Page::Library => self.restore_library_focus(id, w, cx),
            _ => {
                self.resume_page(w, cx);
                let offset = self.manage_scroll;
                let scroll = self.scroll.clone();
                w.on_next_frame(move |w, cx| {
                    scroll.set_offset(offset);
                    if let Some(f) = focus {
                        f.focus(w, cx);
                    }
                    w.refresh();
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn open_instance_settings(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage(id, false, w, cx);
        if self.page == Page::Manage
            && let Some(m) = &self.manager
        {
            m.update(cx, |s, cx| s.show_settings(w, cx));
        }
    }
    pub(crate) fn open_note(
        &self,
        id: String,
        previous: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let svc = self.service.clone();
        let rt = self.runtime.clone();
        let send = self.send.clone();
        let owner = cx.weak_entity();
        let restore = w.focused(cx);
        let field = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(4)
                .default_value(previous.clone().unwrap_or_default())
        });
        let input = field.clone();
        let form = cx.new(|_| Note {
            field,
            previous,
            id,
            service: svc,
            runtime: rt,
            busy: false,
            error: None,
            window: w.window_handle(),
            owner,
            send,
        });
        w.open_dialog(cx, move |d, _, cx| {
            let can = !form.read(cx).busy;
            let restore = restore.clone();
            d.centered()
                .title("游戏便签")
                .w(px(460.))
                .overlay_closable(can)
                .keyboard(can)
                .close_button(can)
                .child(form.clone())
                .on_close(move |_, w, cx| {
                    if let Some(f) = restore.clone() {
                        w.defer(cx, move |w, cx| f.focus(w, cx))
                    }
                })
        });
        w.defer(cx, move |w, cx| {
            input.read(cx).focus_handle(cx).focus(w, cx)
        });
    }
}
struct Note {
    field: Entity<TextareaState>,
    previous: Option<String>,
    id: String,
    service: Arc<AppService>,
    runtime: Handle,
    busy: bool,
    error: Option<String>,
    window: AnyWindowHandle,
    owner: WeakEntity<Desktop>,
    send: tokio::sync::mpsc::UnboundedSender<Event>,
}
impl Note {
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.field.read(cx).value().trim().to_owned();
        if text.encode_utf16().count() > 1024 {
            self.error = Some("便签不能超过 1024 个字符。".into());
            cx.notify();
            return;
        }
        let next = (!text.is_empty()).then_some(text);
        let svc = self.service.clone();
        let previous = self.previous.clone();
        let id = self.id.clone();
        let w = self.window;
        let owner = self.owner.clone();
        let send = self.send.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            svc.set_play_note(&id, previous, next)
                .map(|r| (id, r.settings.play_note))
        });
        cx.spawn(async move |v, cx| {
            match task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message))
            {
                Ok((id, note)) => {
                    let _ = w.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |s, cx| {
                            if let Some(m) = &s.manager {
                                m.update(cx, |m, cx| {
                                    if m.row.instance.id == id {
                                        m.row.instance.play_note = note.clone();
                                        cx.notify()
                                    }
                                })
                            }
                            if let Some(row) = s.shelf.as_mut().and_then(|s| {
                                Arc::make_mut(&mut s.rows)
                                    .iter_mut()
                                    .find(|r| r.instance.id == id)
                            }) {
                                row.instance.play_note = note
                            }
                            cx.notify()
                        });
                    });
                    let _ = send.send(Event::RefreshShelf);
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.error = Some(e);
                        s.busy = false;
                        cx.notify()
                    });
                }
            }
        })
        .detach()
    }
}
impl Render for Note {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Textarea::new(&self.field)
                    .aria_label("游戏便签")
                    .disabled(self.busy),
            )
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_color(cx.theme().danger).child(e)),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("note-save")
                        .primary()
                        .label("保存")
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                ),
            )
    }
}
impl Manage {
    pub(crate) fn can_bookmark(&self, cx: &App) -> bool {
        self.tab == Section::Overview
            && self.worlds.is_none()
            && self.archive.is_none()
            && self.launch.is_none()
            && self.policy.is_none()
            && self.login.is_none()
            && self.mods.is_none()
            && self.presentation.read(cx).can_bookmark()
    }

    pub(crate) fn bookmark(&self, cx: &App) -> Option<ManageBookmark> {
        self.can_bookmark(cx).then(|| ManageBookmark {
            row: self.row.clone(),
            description: self.description.clone(),
            error: self.error.clone(),
            presentation: self.presentation.read(cx).bookmark(),
        })
    }

    pub(crate) fn focus_back(&self, w: &mut Window, cx: &mut App) {
        self.back_focus.focus(w, cx);
    }

    pub(crate) fn instance_id(&self) -> &str {
        &self.row.instance.id
    }

    fn presentation_changed(&mut self, event: &presentation::Published, cx: &mut Context<Self>) {
        let id = &self.row.instance.id;
        match event {
            presentation::Published::Text {
                name,
                description,
                category,
                favorite,
            } => {
                self.description.clone_from(description);
                self.row.category_override = *category;
                self.row.favorite = *favorite;
                if self.row.instance.name != *name {
                    self.row.instance.name.clone_from(name);
                    if let Some(archive) = &self.archive {
                        archive.update(cx, |s, _| s.set_title(name.clone()));
                    }
                }
            }
            presentation::Published::Art(art, cover) => {
                self.row.cover = cover.clone();
                self.row.art = art.clone();
            }
        }
        let _ = self.owner.update(cx, |desktop, cx| {
            let mut renamed = false;
            let mut previous_art = None;
            if let Some(row) = desktop.shelf.as_mut().and_then(|shelf| {
                Arc::make_mut(&mut shelf.rows)
                    .iter_mut()
                    .find(|row| &row.instance.id == id)
            }) {
                match event {
                    presentation::Published::Text {
                        name,
                        category,
                        favorite,
                        description,
                    } if row.instance.name != *name
                        || row.category_override != *category
                        || row.favorite != *favorite
                        || row.description != *description =>
                    {
                        renamed = row.instance.name != *name;
                        row.instance.name.clone_from(name);
                        desktop.library_rows.invalidate();
                        row.category_override = *category;
                        row.favorite = *favorite;
                        row.description.clone_from(description);
                        cx.notify();
                    }
                    presentation::Published::Art(art, cover) => {
                        row.cover = cover.clone();
                        previous_art = Some(std::mem::replace(&mut row.art, art.clone()));
                        cx.notify();
                    }
                    _ => {}
                }
            }
            if let Some(old) = previous_art
                && let Some(shelf) = &desktop.shelf
                && !shelf.rows.iter().any(|row| row.art.id() == old.id())
            {
                cx.defer(move |cx| old.evict_decoded(cx));
            }
            if renamed && let Some(shelf) = &mut desktop.shelf {
                let all = Arc::make_mut(&mut shelf.rows);
                super::distinguish_names(all);
                self.row.namesake = all
                    .iter()
                    .find(|r| r.instance.id == *id)
                    .and_then(|r| r.namesake);
            }
            if renamed && let Some(shelf) = &desktop.shelf {
                desktop.sync_shelf_views(shelf, true, cx);
            }
        });
        cx.notify();
    }

    pub(crate) fn accounts_changed(
        &mut self,
        list: Result<Vec<ylmcl_contract::AccountSummary>, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(p) = &self.login {
            p.update(cx, |p, cx| p.accounts_changed(list, cx));
        }
    }
    pub(crate) fn rebind(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.tab == Section::Mods
            && let Some(mods) = &self.mods
        {
            mods.update(cx, |s, cx| s.reload(cx));
        }
        if let Some(editor) = &self.launch {
            editor.update(cx, |s, _| s.rebind());
        }
        if let Some(p) = &self.login {
            p.update(cx, |p, _| p.rebind(w));
        }
        if let Some(p) = &self.policy {
            p.update(cx, |p, _| p.rebind(w))
        }
    }
    fn show_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.launch.is_none() {
            let editor = cx.new(|cx| {
                crate::settings::Editor::for_instance(
                    self.owner.clone(),
                    self.row.instance.id.clone(),
                    self.service.clone(),
                    self.runtime.clone(),
                    cx,
                )
            });
            self.launch_saved = Some(cx.subscribe(
                &editor,
                |s, _, _: &crate::settings::LaunchOptionsSaved, cx| {
                    if let Some(owner) = s.owner.upgrade() {
                        let _ = owner.read(cx).send.send(Event::RefreshShelf);
                    }
                },
            ));
            self.launch = Some(editor);
        }
        if self.policy.is_none() {
            let policy = cx.new(|cx| {
                crate::java::policy::Policy::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.row.instance.id.clone(),
                    w,
                    cx,
                )
            });
            self.java_saved = Some(cx.subscribe(
                &policy,
                |s, _, saved: &crate::java::policy::Saved, cx| {
                    if let Some(editor) = &s.launch {
                        editor.update(cx, |e, cx| e.saved_java(saved.0.clone(), cx));
                    }
                },
            ));
            self.policy = Some(policy);
        }
        if self.login.is_none() {
            self.login = Some(cx.new(|cx| {
                crate::accounts::policy::Policy::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.row.instance.id.clone(),
                    self.owner.clone(),
                    w,
                    cx,
                )
            }));
        }
        self.tab = Section::Settings;
        cx.notify()
    }

    pub(crate) fn session_ended(&mut self, cx: &mut Context<Self>) {
        if self.tab == Section::Worlds && let Some(panel) = &self.worlds {
            panel.update(cx, |s, cx| s.refresh_after_game(cx));
        }
    }
    pub(crate) fn recovered_world(&mut self, folder: String, cx: &mut Context<Self>) {
        if let Some(panel) = &self.worlds {
            panel.update(cx, |s, cx| s.recovered(folder, cx));
        }
    }
    pub(crate) fn show_worlds(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.worlds.is_none() {
            self.worlds = Some(cx.new(|cx| worlds::Panel::new(self, w, cx)));
        }
        self.tab = Section::Worlds;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify()
    }

    pub(crate) fn can_receive_resource(&self, cx:&App)->bool {
        self.mods.as_ref().is_none_or(|view| !view.read(cx).blocked())
    }

    pub(crate) fn reload_dropped_mods(&mut self,cx:&mut Context<Self>) {
        if let Some(desk) = &self.mods {
            desk.update(cx, |s,cx|s.reload(cx));
        }
    }

    pub(crate) fn receive_local(&mut self,kind:ylmcl_app::intake::Kind,path:std::path::PathBuf,w:&mut Window,cx:&mut Context<Self>){
        use ylmcl_app::intake::Kind;
        self.scroll.set_offset(point(px(0.),px(0.)));
        match kind {
            Kind::World=>{
                self.show_worlds(w,cx);
                if let Some(worlds)=&self.worlds && !worlds.update(cx,|s,cx|s.receive(path,cx)){
                    w.push_notification("请先完成当前的世界操作，再拖入存档。",cx)
                }
            }
            Kind::Checklist=>super::checklist::dropped(super::checklist::Target {
                id:self.row.instance.id.clone(),name:Some(self.row.display_name()),
                directory:self.data.clone(),service:self.service.clone(),files:self.files.clone()
            },path,w,cx),
            Kind::Selection=>{
                self.show_archive(cx);
                if let Some(editor)=&self.archive{
                    editor.update(cx,|s,cx|s.dropped_plan(path,w,cx));
                }
            }
            Kind::ResourcePack|Kind::Shaders|Kind::Addons|Kind::Archive|Kind::Folder=>self.dropped_addons(kind,path,w,cx),
            Kind::Image=>{
                self.tab=Section::Overview;
                self.presentation.update(cx,|s,cx|s.drop_cover(path,cx));
            }
            _=>return,
        }
        cx.notify()
    }

    fn show_mods(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.tab == Section::Mods;
        self.tab = Section::Mods;
        if let Some(mods) = &self.mods {
            if !was_open {
                mods.update(cx, |s, cx| s.reload(cx));
            }
        } else {
            let desk = cx.new(|cx| {
                super::mods::ModDesk::new(
                    self.row.instance.id.clone(),
                    self.data.clone(),
                    self.service.clone(),
                    self.runtime.clone(),
                    self.files.clone(),
                    w,
                    cx,
                )
            });
            self.mod_nav = Some(cx.subscribe(&desk, |s, _, event, cx| {
                let owner = s.owner.clone();
                let editor = cx.entity_id();
                let Some(window) = owner.upgrade().map(|d| d.read(cx).window) else {
                    return;
                };
                let (id, browse) = match event {
                    super::mods::Navigate::Browse(id) => (id.clone(), true),
                    super::mods::Navigate::Tasks(id) => (id.clone(), false),
                };
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, w, cx| {
                        let _ = owner.update(cx, |d, cx| {
                            if d.page != Page::Manage
                                || d.manager.as_ref().is_none_or(|m| m.entity_id() != editor)
                            {
                                return;
                            }
                            if browse {
                                d.browse_mods_for_instance(&id, w, cx);
                            } else {
                                d.browse_focus = w.focused(cx);
                                d.open_transfers(Some(id), cx);
                            }
                        });
                    });
                });
            }));
            self.mods = Some(desk);
        }
        cx.notify();
    }
    fn folder(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let id = self.row.instance.id.clone();
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            let d = svc.instance_directories(&id).map_err(|e| e.message)?;
            let p = match kind {
                "mods" => d.writable_dir.join("mods"),
                "saves" => d.writable_dir.join("saves"),
                _ => d.version_dir,
            };
            if p.is_dir() {
                Ok(p)
            } else {
                Err(format!("目录不存在或不可访问：{}", p.display()))
            }
        });
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                match result {
                    Ok(p) => cx.open_with_system(&p),
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
}
impl Render for Manage {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement {
        let compact=window.viewport_size().height<px(696.);
        let t = cx.theme();
        let row = &self.row;
        let mut body = ui::column().w_full().gap_4();
        if self.tab == Section::Settings {
            body = body
                .max_w(rems(62.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(crate::settings::title("这份游戏的启动配置"))
                                .child(crate::settings::muted(
                                    "单独设置只影响这个实例，其余项目跟随启动器。",
                                    cx,
                                )),
                        )
                        .child(
                            Button::new("view-launch-defaults")
                                .ghost()
                                .label("查看全局默认值")
                                .icon(Icon::from(assets::IconName::ArrowRight).size(px(16.)))
                                .on_click(cx.listener(|s, _, w, cx| {
                                    // Saving the current visit reads this editor. Finish
                                    // handling the click before the host parks the page.
                                    let owner=s.owner.clone();
                                    let editor=cx.entity_id();
                                    w.defer(cx,move |w,cx|{
                                        let _=owner.update(cx,|desktop,cx|{
                                            if desktop.page!=Page::Manage || desktop.manager.as_ref().is_none_or(|m|m.entity_id()!=editor) {
                                                return;
                                            }
                                            desktop.show_preferences(w,cx);
                                            if desktop.page==Page::Settings && let Some(p)=&desktop.settings_page{
                                                p.update(cx,|panel,cx|panel.show_game_defaults(cx));
                                            }
                                        });
                                    });
                                })),
                        ),
                )
                .child(self.policy.as_ref().expect("settings opened").clone())
                .children(self.login.clone())
                .children(self.launch.clone());
        } else if self.tab == Section::Worlds {
            body = body.children(self.worlds.clone());
        } else if self.tab == Section::Archive {
            body = body.children(self.archive.clone());
        } else if self.tab == Section::Overview {
            let name = row.instance.play_note.clone();
            body = body
                .when(self.repair_first, |b| b.child(self.maintenance_actions(cx)))
                .children(
                    self.description
                        .iter()
                        .map(|text| ui::note(text.clone(), cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            workbench_action(
                                "instance-worlds", assets::IconName::Map, "世界存档",
                                "备份、恢复、导入", cx,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.show_worlds(w, cx))),
                        )
                        .child(
                            workbench_action(
                                "instance-mod-shortcut",
                                assets::IconName::Puzzle,
                                "管理模组",
                                "添加、停用、更新",
                                cx,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.show_mods(w, cx))),
                        )
                        .when(row.instance.installed, |actions| {
                            actions.child(
                                workbench_action(
                                    "open-play-checklist",
                                    assets::IconName::Users,
                                    "联机前核对",
                                    "核对版本和模组",
                                    cx,
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        super::checklist::open(
                                            super::checklist::Target {
                                                id: s.row.instance.id.clone(),
                                                name: Some(s.row.instance.name.clone()),
                                                directory: s.data.clone(),
                                                service: s.service.clone(),
                                                files: s.files.clone(),
                                            },
                                            super::checklist::Purpose::Friends,
                                            w,
                                            cx,
                                        );
                                    },
                                )),
                            )
                        })
                        .child(
                            workbench_action(
                                "open-instance-moments",
                                assets::IconName::Camera,
                                "游戏时刻",
                                "保存截图和便签",
                                cx,
                            )
                            .on_click(cx.listener(|s, _, w, cx| {
                                if let Some(desktop) = s.owner.upgrade() {
                                    let home = desktop.read(cx).home_scene.clone();
                                    super::moments::open(
                                        s.row.instance.id.clone(),
                                        s.row.instance.name.clone(),
                                        s.service.clone(),
                                        s.files.clone(),
                                        home,
                                        w,
                                        cx,
                                    );
                                }
                            })),
                        ),
                )
                .child(
                    ui::panel(cx)
                        .gap_3()
                        .child(
                            ui::toolbar()
                                .child(
                                    ui::row()
                                        .child(
                                            ui::icon(assets::IconName::NotebookPen)
                                                .text_color(t.primary),
                                        )
                                        .child(ui::section("游戏便签")),
                                )
                                .child(
                                    Button::new("write-note")
                                        .ghost()
                                        .icon(ui::icon(assets::IconName::Pencil))
                                        .label(if name.is_some() {
                                            "编辑便签"
                                        } else {
                                            "写张便签"
                                        })
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            let _ = s.owner.update(cx, |d, cx| {
                                                d.open_note(
                                                    s.row.instance.id.clone(),
                                                    s.row.instance.play_note.clone(),
                                                    w,
                                                    cx,
                                                )
                                            });
                                        })),
                                ),
                        )
                        .child(if let Some(note) = name {
                            div().child(note)
                        } else {
                            ui::note("记下坐标、下一次的计划，或留一句提醒在首页。", cx)
                        }),
                )
                .child(
                    ui::toolbar()
                        .gap_2()
                        .child(
                            ui::row()
                                .child(
                                    ui::icon(assets::IconName::FolderOpen)
                                        .text_color(t.muted_foreground),
                                )
                                .child(ui::section("游戏文件夹")),
                        )
                        .child(
                            ui::row().flex_wrap().children(
                                [
                                    ("version", "版本文件夹"),
                                    ("saves", "存档文件夹"),
                                    ("mods", "Mod 文件夹"),
                                ]
                                .map(|(k, label)| {
                                    Button::new(k)
                                        .ghost()
                                        .label(label)
                                        .child(ui::icon(assets::IconName::ArrowUpRight))
                                        .on_click(cx.listener(move |s, _, _, cx| s.folder(k, cx)))
                                }),
                            ),
                        ),
                )
                .child(
                    ui::row().gap_2().flex_wrap()
                        .child(
                            workbench_action(
                                "copy-game-environment", assets::IconName::Layers, "复制游戏环境",
                                "另建一份游戏，不带世界存档", cx,
                            )
                            .tooltip("复制游戏、模组和配置。要带上世界，请在「世界存档」里选择复制。")
                            .on_click(cx.listener(|s, _, w, cx| worlds::Panel::environment(s, w, cx))),
                        )
                        .child(
                            workbench_action(
                                "instance-keys", assets::IconName::ArrowRight, "继承快捷键",
                                "沿用其他游戏的按键，或撤销上次继承", cx,
                            )
                            .on_click(cx.listener(|s, _, w, cx| {
                                let _ = s.owner.update(cx, |d, cx| {
                                    d.inherit_keys(&s.row.instance.id, w, cx)
                                });
                            })),
                        )
                )
                .child(self.presentation.clone())
                .when(!self.repair_first, |b| b.child(self.maintenance_actions(cx)));
        } else {
            body = body.children(self.mods.clone());
        }
        let back = match self.owner.upgrade().map(|e| e.read(cx).manage_from) {
            Some(Page::Library) => "返回游戏库",
            Some(Page::Java) => "返回 Java 环境",
            Some(Page::Diagnostics) => "返回运行与诊断",
            Some(Page::Transfers) => "返回下载任务",
            Some(Page::Resources) => "返回资源详情",
            Some(Page::Catalog) => "返回发现",
            Some(Page::Settings) => "返回设置",
            _ => "返回游玩",
        };
        let active_owner = self.owner.upgrade();
        let loaded = active_owner.as_ref().map(|d| d.read(cx));
        let can_start = loaded.is_some_and(|desk| desk.can_launch_managed(&row.instance.id));
        let ribbon_height=px(if compact {78.}else{92.});
        let banner = ui::row()
            .h(ribbon_height)
            .w_full()
            .relative()
            .overflow_hidden()
            .gap_4()
            .flex_shrink_0()
            .p(px(if compact {10.}else{14.}))
            .bg(t.secondary)
            .rounded(px(14.))
            .children(self.landscape.read(cx).instance_ribbon(t.secondary,ribbon_height))
            .child(
                Button::new("back-instance")
                    .ghost()
                    .icon(Icon::from(assets::IconName::ArrowLeft).size(px(16.)))
                    .track_focus(&self.back_focus)
                    .relative()
                    .accessibility_label(back)
                    .tooltip(back)
                    .size(px(36.))
                    .on_click(cx.listener(|s, _, w, cx| {
                        // History reads the current editor to recover its instance ID.
                        // Leave this entity's update before asking the shell to navigate.
                        let id = s.row.instance.id.clone();
                        crate::navigation::after_event(
                            s.owner.clone(),
                            w.window_handle(),
                            Page::Manage,
                            cx,
                            move |d, w, cx| d.return_from_instance(id, w, cx),
                        );
                    })),
            )
            .child(
                img(row.artwork()).load_on_paint()
                    .size(px(if compact{49.}else{64.}))
                    .object_fit(ObjectFit::Contain)
                    .flex_shrink_0(),
            )
            .child(
                ui::column()
                    .relative()
                    .gap_1()
                    .flex_1()
                    .max_w(relative(0.57))
                    .child(
                        div()
                            .id("instance-name")
                            .w_full()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(26.))
                            .line_height(px(34.))
                            .child(row.display_name())
                            .tooltip({
                                let name = format!(
                                    "{}\n{}",
                                    row.display_name(),
                                    row.instance.game_dir.display()
                                );
                                move |w, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                        .build(w, cx)
                                }
                            }),
                    )
                    .child(ui::note(subtitle(&row.instance), cx).truncate()),
            )
            .child(div().flex_1())
            .children(loaded.and_then(|s|s.launch_status(&row.instance.id,false,cx)))
            .when(self.tab == Section::Overview && can_start, |b| {
                b.child(
                    Button::new("play-this-game")
                        .relative()
                        .primary()
                        .icon(ui::icon(assets::IconName::Play))
                        .label("启动游戏")
                        .h(px(39.))
                        .min_w(px(124.))
                        .tooltip("游戏窗口打开后，首页会记住这份游戏。")
                        .on_click(cx.listener(|s, _, w, cx| {
                            launch_viewed_game(s.owner.clone(), s.row.instance.id.clone(), w, cx);
                        })),
                )
            })
            .children(loaded.map(|d| {
                d.wardrobe_shortcut(
                    self.owner.clone(),
                    Page::Manage,
                    if compact { 70. } else { 84. },
                    cx,
                )
            }));
        let tabs = ui::row()
            .w_full()
            .flex_shrink_0()
            .gap_1()
            .flex_wrap()
            .children(
                [
                    (Section::Overview, "概览", "概览", assets::IconName::Box),
                    (Section::Worlds, "世界", "世界存档", assets::IconName::Map),
                    (Section::Mods, "Mod 管理", "模组", assets::IconName::Puzzle),
                    (
                        Section::Settings,
                        "设置",
                        "启动设置",
                        assets::IconName::SlidersHorizontal,
                    ),
                    (Section::Archive, "导出", "导出", assets::IconName::Package),
                ]
                .map(|(tab, id, label, glyph)| {
                    ui::tab(id, label, glyph, self.tab == tab, cx).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if s.tab != tab {
                                s.scroll.set_offset(point(px(0.), px(0.)));
                            }
                            if tab == Section::Settings {
                                s.show_settings(w, cx);
                                return;
                            }
                            if tab == Section::Worlds {
                                s.show_worlds(w,cx);
                                return;
                            }
                            if tab == Section::Archive {
                                s.show_archive(cx);
                                return;
                            }
                            if tab == Section::Mods {
                                s.show_mods(w, cx);
                                return;
                            }
                            s.tab = tab;
                            cx.notify()
                        },
                    ))
                }),
            );
        ui::column()
            .size_full()
            .min_h_0()
            .gap(px(if compact{8.}else{12.}))
            .child(banner)
            .child(tabs)
            .child(
                div()
                    .id("game-details-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pt_1()
                    .pr_1()
                    .pb_5()
                    .child(body)
                    .children(self.error.clone().map(|e| ui::message(e, true, cx))),
            )
    }
}

impl Manage {
    fn show_archive(&mut self, cx: &mut Context<Self>) {
        if self.archive.is_none() {
            self.archive = Some(cx.new(|cx| {
                super::archive::Panel::new(
                    self.archives.clone(),
                    self.row.instance.id.clone(),
                    self.row.instance.name.clone(),
                    cx,
                )
            }));
        }
        #[cfg(windows)]
        if let Some(panel) = &self.archive {
            let ready = self
                .owner
                .upgrade()
                .and_then(|d| {
                    d.read(cx).shelf.as_ref().and_then(|shelf| {
                        shelf
                            .rows
                            .iter()
                            .find(|r| r.instance.id == self.row.instance.id)
                            .map(|r| r.instance.installed)
                    })
                })
                .unwrap_or(self.row.instance.installed);
            panel.update(cx, |p, cx| {
                p.set_script_installed(ready);
                cx.notify();
            });
        }
        self.tab = Section::Archive;
        cx.notify();
    }
}

/// The overview and first-world prompt use the same launch guards. Check the
/// owner after the child event so a fast navigation cannot launch a stale game.
fn launch_viewed_game(
    owner: WeakEntity<Desktop>,
    id: String,
    w: &Window,
    cx: &mut App,
) {
    crate::navigation::after_event(owner, w.window_handle(), Page::Manage, cx, move |desk, w, cx| {
        if desk.manager.as_ref().is_some_and(|m| m.read(cx).instance_id() == id)
            && desk.can_launch_managed(&id)
        {
            desk.launch(id, cx.global::<crate::preferences::Preferences>().launch_window, w);
            cx.notify();
        }
    });
}

fn workbench_action(
    id: &'static str,
    icon: assets::IconName,
    title: &'static str,
    detail: &'static str,
    cx: &App,
) -> Button {
    let t = cx.theme();
    Button::new(id)
        .outline()
        .accessibility_label(title)
        .bg(t.secondary)
        .rounded(px(12.))
        .border_color(t.border.opacity(0.65))
        .h(px(74.))
        .min_w(px(194.))
        .max_w_full()
        .flex_1()
        .justify_start()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .w_full()
                .px_1()
                .child(
                    div()
                        .size(px(36.))
                        .flex_shrink_0()
                        .rounded(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(t.primary.opacity(0.095))
                        .child(Icon::from(icon).size(px(19.)).text_color(t.primary)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .items_start()
                        .gap(px(2.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(ui::note(detail, cx).max_w_full().truncate()),
                ),
        )
}
