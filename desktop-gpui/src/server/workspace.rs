use super::*;
use gpui_kit::component::WindowExt as _;
use crate::picker::{self, Choice, Confirm, Picker};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::time::Duration;
use tokio::runtime::Handle;
mod client_links;
mod command_input;
pub(super) mod detach;
#[cfg(all(test, windows))]
mod detach_fixture;
mod library;
mod mcdr;
mod observation;
mod panels;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod parked_config_fixture;
pub(super) mod workbench;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod workbench_fixture;

#[derive(Clone, Copy, PartialEq, Eq,Debug)]
pub(super) enum Tab {
    Overview,
    Terminal,
    Players,
    Setup,
    Config,
    Changes,
    Backups,
    Points,
    Extensions,
    Preferences,
    Duty,
    Library,
    Create,
    Tasks,
    Downloads,
    Connect,
}
impl Tab {
    pub(super) fn is_global(self) -> bool {
        matches!(
            self,
            Self::Library | Self::Create | Self::Tasks | Self::Downloads | Self::Connect
        )
    }

    pub(super) fn reads_console(self) -> bool {
        matches!(self, Self::Overview | Self::Terminal)
    }
}
type SaveSelection = (u64, Option<String>);

// A navigation preference has a single current value. Never coalesce
// commands or actual server writes. Finish the last unseen preference
// even if the workspace was closed while a previous write was in flight.
async fn save_selections(
    path: PathBuf,
    mut requests: tokio::sync::watch::Receiver<SaveSelection>,
    failures: tokio::sync::watch::Sender<Option<(u64, String)>>,
) {
    while requests.changed().await.is_ok() {
        let (revision, id) = requests.borrow_and_update().clone();
        let path = path.clone();
        let result = tokio::task::spawn_blocking(move || {
            if let Some(id) = id {
                let value = serde_json::to_vec(&id).map_err(|e| e.to_string())?;
                ylmcl_storage::write_atomic_blocking(path, &value).map_err(|e| e.to_string())
            } else {
                match std::fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                    _ => Ok(()),
                }
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        if let Err(e) = result {
            let _ = failures.send(Some((revision, e)));
        }
    }
}

pub struct ToPlayer;
impl EventEmitter<ToPlayer> for Workspace {}
impl EventEmitter<super::clients::JoinClient> for Workspace {}
pub struct Workspace {
    pub(super) data: PathBuf,
    pub(super) service: Arc<AppService>,
    pub(super) runtime: Handle,
    window: AnyWindowHandle,
    pub(super) rows: Vec<ServerRow>,
    pub(super) selected: Option<String>,
    pub(super) import: library::Import,
    pub(super) detached: Option<detach::LocalRegistration>,
    pub(super) connection: Option<Entity<super::remote::Connect>>,
    pub(super) remote: Option<Entity<super::remote::Session>>,
    panel_gateway: super::remote::Gateway,
    pub(super) intake: Option<Entity<super::intake::Intake>>,
    pub(super) selector: Picker,
    pub(super) details: Option<ContextInfo>,
    pub(super) client_links: client_links::ClientLinks,
    pub(super) status: Option<Status>,
    pub(super) journal: Journal,
    pub(super) tab: Tab,
    pub(super) client_settings: bool,
    pub(super) linked: Option<Value>,
    pub(super) workshop: Option<super::workshop::Workshop>,
    saved_workshops: std::collections::HashMap<String, super::workshop::Workshop>,
    pub(super) players: Option<Entity<super::players::Players>>,
    pub(super) duty: Entity<super::duty::Duty>,
    pub(super) command: Entity<InputState>,
    command_history: command_input::CommandHistory,
    pub(super) command_shortcuts: Option<workbench::ShortcutEditor>,
    parked_shortcuts: std::collections::HashMap<String, workbench::ShortcutDraft>,
    pub(super) filter: Entity<InputState>,
    pub(super) jar_picker: Picker,
    pub(super) evidence: Option<(Vec<Line>, usize)>,
    pub(super) reviewed: bool,
    pub(super) follow: bool,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) intro: std::cell::OnceCell<crate::art::SkyPreview>,
    pub(super) core: Entity<crate::command_core::Core>,
    pub(super) modules: Entity<crate::modules::Modules>,
    pub(super) notice: Option<Result<String, String>>,
    pub(super) read_error: Option<String>,
    pub(super) writing: bool,
    pub(super) installed: bool,
    pub(super) loading: bool,
    active: bool,
    ticket: u64,
    timer: Option<Task<()>>,
    read_request: Option<tokio::task::AbortHandle>,
    read_capacity: Arc<tokio::sync::Semaphore>,
    first: bool,
    positions: tokio::sync::watch::Sender<SaveSelection>,
    _subscriptions: Vec<Subscription>,
}
impl Workspace {
    #[cfg(all(windows,feature="ui-replay"))]
    pub(crate) fn replay_status(&self,cx:&App)->serde_json::Value {
        serde_json::json!({"tab":format!("{:?}",self.tab),"active":self.active,"core":self.core.read(cx).probe(cx),
            "reading":self.loading,"writing":self.writing,"installed":self.installed,"count":self.rows.len(),
            "selected":self.selected,"details":self.details.is_some(),"error":self.read_error.is_some(),
            "state":self.status.as_ref().map(|s|s.state.as_str()),
            "generation":self.status.as_ref().and_then(|s|s.generation.as_deref()),
            "trial":self.details.as_ref().is_some_and(|v|v.lineage.is_some())})
    }
    pub(super) fn is_open(&self) -> bool {
        self.active
    }
    pub fn new(
        data: PathBuf,
        service: Arc<AppService>,
        runtime: Handle,
        modules: Entity<crate::modules::Modules>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selector = picker::new(w, cx);
        let jar_picker = picker::new(w, cx);
        let command = cx.new(|cx| InputState::new(w, cx).placeholder("输入服务器指令，例如 list"));
        let filter = cx.new(|cx| InputState::new(w, cx).placeholder("筛选日志内容"));
        let client_search = cx.new(|cx| InputState::new(w, cx).placeholder("查找客户端名称或版本"));
        let search_sub = cx.subscribe(&client_search, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        let a = cx.subscribe(&selector, |s, _, e: &Confirm, cx| {
            let Confirm(id) = e;
            if !s.writing {
                let id = Some(id.clone());
                s.with_window(cx, move |s, w, cx| {
                    if s.tab.is_global() {
                        s.tab = Tab::Overview;
                        s.show_intake(Tab::Overview, cx);
                    }
                    s.change_selection(id, w, cx);
                })
            }
        });
        let b = cx.subscribe(&filter, |s, input, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.journal
                    .set_filter(input.read(cx).value().as_ref(), s.journal.channel);
                if s.follow { s.scroll_to_tail(); }
                cx.notify()
            }
        });
        let c = cx.subscribe(&command, |s, _, e: &InputEvent, cx| {
            match e {
                InputEvent::PressEnter { .. } => s.send_command(cx),
                InputEvent::Change if s.tab == Tab::Terminal => cx.notify(),
                _ => {}
            }
        });
        let d = cx.subscribe(&jar_picker, |s, _, e: &Confirm, cx| {
            let Confirm(jar) = e;
            s.set_preference("jar", json!(jar), cx)
        });
        let path = data.join("native-desktop/operator-selection.json");
        let (positions, requests) = tokio::sync::watch::channel((0, None));
        let (failures, mut errors) = tokio::sync::watch::channel(None);
        runtime.spawn(save_selections(path, requests, failures));
        cx.spawn(async move |view, cx| {
            while errors.changed().await.is_ok() {
                let Some((revision, error)) = errors.borrow_and_update().clone() else {
                    continue;
                };
                if view
                    .update(cx, |s, cx| {
                        if s.positions.borrow().0 == revision {
                            s.notice = Some(Err(format!("未保存本次选服：{error}")));
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let duty = cx.new(|cx| super::duty::Duty::new(data.clone(), runtime.clone(), w, cx));
        let link_sub = cx.subscribe(&duty, |s: &mut Self, _, e: &super::duty::OpenLinked, cx| {
            if s.selected.as_ref() != Some(&e.server) {
                return;
            }
            let tab = match e.link["kind"].as_str() {
                Some("backup") => Tab::Backups,
                Some("draft" | "maintenance") => Tab::Changes,
                Some("plugin") => Tab::Extensions,
                Some("server") => Tab::Overview,
                _ => return,
            };
            s.linked = Some(e.link.clone());
            s.goto(tab, cx);
        });
        Self {
            duty,
            players: None,
            workshop: None,
            linked: None,
            saved_workshops: Default::default(),
            panel_gateway: super::remote::Gateway::new(data.clone(), runtime.clone()),
            data,
            service,
            runtime,
            window: w.window_handle(),
            rows: vec![],
            selected: None,
            import: library::Import::default(),
            detached: None,
            intake: None,
            connection: None,
            remote: None,
            selector,
            details: None,
            client_links: client_links::ClientLinks::new(client_search),
            status: None,
            journal: Default::default(),
            tab: Tab::Overview,
            client_settings:false,
            command,
            command_history: Default::default(),
            command_shortcuts: None,
            parked_shortcuts: Default::default(),
            filter,
            jar_picker,
            evidence: None,
            reviewed: false,
            follow: true,
            scroll: UniformListScrollHandle::new(),
            modules,
            intro: Default::default(),
            core: cx.new(|_| crate::command_core::Core::new()),
            notice: None,
            read_error: None,
            writing: false,
            installed: false,
            loading: false,
            active: false,
            ticket: 0,
            timer: None,
            read_request: None,
            read_capacity: Arc::new(tokio::sync::Semaphore::new(2)),
            first: true,
            positions,
            _subscriptions: vec![a, b, c, d, link_sub, search_sub],
        }
    }
    pub(crate) fn can_release_tail(&self) -> bool {
        !self.active
            && self.follow
            && !self.journal.filtered()
            && !self.journal.lines.is_empty()
            && self.journal.warning.is_none()
    }

    pub(crate) fn release_tail(&mut self) {
        if self.can_release_tail() {
            self.journal.clear();
        }
    }

    pub(crate) fn receive_material(&self,path:&std::path::Path,w:&mut Window,cx:&mut Context<Self>)->bool{
        if self.tab!=Tab::Backups||!self.active||self.writing{return false}
        self.workshop.as_ref().is_some_and(|p|p.receive_material(path,w,cx))
    }
    pub(crate) fn local_destination(&self)->Option<(String,String)>{
        self.selected_row().filter(|row|self.active && self.installed && !self.writing && row.provider.is_none())
            .map(|row|(row.id.clone(),row.caption()))
    }
    pub(crate) fn receive_extension(&mut self,id:String,path:PathBuf,cx:&mut Context<Self>){
        if self.local_destination().is_none_or(|row|row.0!=id){
            self.notice=Some(Err("请先选择目标本机服务器。".into()));
            cx.notify();
            return;
        }
        self.goto(Tab::Extensions,cx);
        self.with_window(cx,move|s,w,cx|{
            if !s.active||s.tab!=Tab::Extensions || s.selected.as_ref()!=Some(&id){return}
            if !s.workshop.as_ref().is_some_and(|work|work.receive_extension(&id,path,cx)){
                w.push_notification("当前服务器正在处理其他操作，请稍后再拖入。",cx)
            }
        });
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.release_intro(cx);
        self.core.update(cx,|core,_|core.leave());
        if let Some(work) = &self.workshop {
            work.suspend(cx)
        }
        for picker in [&self.selector, &self.jar_picker] {
            picker.update(cx, |p, cx| p.close(cx))
        }
        if let Some(intake) = &self.intake {
            intake.update(cx, |i, cx| i.show(None, cx));
        }
        self.active = false;
        self.sync_remote(cx);
        if self.tab == Tab::Connect {
            self.connection = None;
            self.tab = Tab::Library;
        }
        self.timer = None;
        if let Some(read) = self.read_request.take() {
            read.abort()
        }
        self.ticket += 1;
        self.loading = false;
    }
    pub fn enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.active = true;
        self.client_links.invalidate();
        self.window = w.window_handle();
        if let Some(workshop) = &mut self.workshop {
            workshop.resume_view(self.tab, w, cx);
        }
        if let Some(intake) = &self.intake {
            intake.update(cx, |i, cx| i.bind_window(w, cx));
        }
        self.status = None;
        if self.writing {
            return;
        }
        self.reload_fleet(self.selected.clone(), cx);
        if self.tab.is_global() && self.installed {
            self.show_intake(self.tab, cx);
        }
        if self.tab == Tab::Setup
            || self.workshop.is_some()
                && matches!(
                    self.tab,
                    Tab::Config | Tab::Changes | Tab::Extensions | Tab::Points | Tab::Backups
                )
        {
            self.goto(self.tab, cx)
        }
    }
    pub(in crate::server) fn cancel_observation(&mut self) {
        self.next_read();
    }

    fn next_read(&mut self) -> u64 {
        self.timer = None;
        if let Some(read) = self.read_request.take() {
            read.abort()
        }
        self.ticket += 1;
        self.ticket
    }
    fn run_read<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> tokio::task::JoinHandle<Result<T, String>> {
        let capacity = self.read_capacity.clone();
        let task = self.runtime.spawn(async move {
            let permit = capacity.acquire_owned().await.map_err(|e| e.to_string())?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                work()
            })
            .await
            .map_err(|e| e.to_string())?
        });
        self.read_request = Some(task.abort_handle());
        task
    }
    pub(super) fn with_window(
        &self,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let view = cx.weak_entity();
        let w = self.window;
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| apply(s, w, cx));
            });
        });
    }
    pub(super) fn reload_fleet(&mut self, wanted: Option<String>, cx: &mut Context<Self>) {
        self.reload_to(wanted,None,cx)
    }

    pub(super) fn open_promoted_draft(&mut self,id:String,cx:&mut Context<Self>){
        if !self.is_open() || self.writing {return;}
        self.reload_to(Some(id),Some(Tab::Changes),cx);
    }

    pub(crate) fn choose_extension_target(&mut self,id:String,path:PathBuf,cx:&mut Context<Self>){
        if !self.active||self.writing{return}
        self.reload_destination(Some(id.clone()),Some(Tab::Extensions),Some((id,path)),cx)
    }
    fn reload_to(&mut self,wanted:Option<String>,destination:Option<Tab>,cx:&mut Context<Self>){
        self.reload_destination(wanted,destination,None,cx)
    }
    fn reload_destination(&mut self,wanted:Option<String>,destination:Option<Tab>,extension:Option<(String,PathBuf)>,cx:&mut Context<Self>){
        let origin=self.tab;
        let key = self.next_read();
        self.loading = true;
        let data = self.data.clone();
        let first = self.first;
        let task = self.run_read(move || {
            let rows = fleet(&data)?;
            let saved = if first && wanted.is_none() {
                match std::fs::read(data.join("native-desktop/operator-selection.json")) {
                    Ok(bytes) => serde_json::from_slice::<String>(&bytes)
                        .map(Some)
                        .map_err(|e| format!("上次选服记录无效：{e}")),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e.to_string()),
                }
            } else {
                Ok(wanted)
            };
            Ok((rows, saved))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = view.update(cx, |s, cx| {
                if !s.active || s.ticket != key {
                    return;
                }
                match result {
                    Ok((rows, saved)) => {
                        let valid = saved.is_ok();
                        let wanted = match saved {
                            Ok(id) => id,
                            Err(e) => {
                                s.notice = Some(Err(e));
                                None
                            }
                        };

                        s.installed = true;
                        s.read_error = None;
                        let selected = wanted
                            .as_ref()
                            .filter(|id| rows.iter().any(|r| r.id == id.as_str()))
                            .cloned()
                            .or_else(|| {
                                (valid && s.first && wanted.is_none() && rows.len() == 1)
                                    .then(|| rows[0].id.clone())
                            });
                        let missing = wanted.is_some() && selected.is_none();
                        if s.first && selected.is_none() && s.tab == Tab::Overview {
                            s.tab = Tab::Library;
                        }
                        s.first = false;
                        s.rows = rows;
                        s.with_window(cx, move |s, w, cx| {
                            if s.ticket != key {
                                return;
                            }
                            if destination.is_some() && (s.tab!=origin || s.writing) {
                                s.loading=false;
                                cx.notify();
                                return;
                            }
                            let choices = super::fleet_choices(&s.rows);
                            picker::sync(&s.selector, choices, selected.as_ref(), w, cx);
                            s.change_selection(selected, w, cx);
                            if let Some(tab)=destination && !missing && s.selected_row().is_some_and(|r|r.provider.is_none()){
                                if let Some((id,path))=extension {
                                    s.receive_extension(id,path,cx)
                                }else{s.goto(tab,cx)}
                            }
                            if missing {
                                s.notice =
                                    Some(Err("上次选择的服务器已不在清单中，请重新选择".into()));
                                cx.notify()
                            }
                        });
                    }
                    Err(e) => {
                        s.rows.clear();
                        s.sync_remote(cx);
                        s.selected = None;
                        s.details = None;
                        s.status = None;
                        s.journal.clear();
                        s.installed = false;
                        s.loading = false;
                        s.read_error = Some(e);
                        s.with_window(cx, |s, w, cx| {
                            if !s.installed {
                                picker::sync(&s.selector, vec![], None, w, cx)
                            }
                            cx.notify()
                        })
                    }
                };
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn change_selection(&mut self, id: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        if self.update_selection(id, cx) {
            self.command.update(cx, |i, cx| i.set_value("", w, cx));
            self.filter.update(cx, |i, cx| i.set_value("", w, cx));
        }
        self.sync_remote(cx);
        self.read(true, cx)
    }

    fn update_selection(&mut self, id: Option<String>, cx: &mut Context<Self>) -> bool {
        let changed = self.selected != id;
        if changed {
            self.positions.send_modify(|(revision, latest)| {
                *revision = revision.wrapping_add(1);
                latest.clone_from(&id);
            });
            if let (Some(key), Some(work)) = (self.selected.take(), self.workshop.take()) {
                work.suspend(cx);
                self.saved_workshops.insert(key, work);
            }
            self.workshop = id.as_ref().and_then(|key| self.saved_workshops.remove(key));
            self.players = None;
            self.selected = id;
            if !self.tab.is_global() {
                self.tab = Tab::Overview;
            }
            self.evidence = None;
            self.details = None;
            self.status = None;
            self.journal.clear();
            self.reviewed = false;
            self.notice = None;
            self.read_error = None;
            self.command_history.finish_browse();
            self.scroll = UniformListScrollHandle::new();
        }
        changed
    }
    pub(super) fn selected_row(&self) -> Option<&ServerRow> {
        self.selected
            .as_ref()
            .and_then(|id| self.rows.iter().find(|r| &r.id == id))
    }
    fn begin_write(&mut self, cx: &mut Context<Self>) -> bool {
        if self.writing {
            return false;
        }
        self.next_read();
        self.writing = true;
        self.notice = None;
        cx.notify();
        true
    }
    fn finish(
        &mut self,
        result: Result<(), String>,
        success: &str,
        full: bool,
        cx: &mut Context<Self>,
    ) {
        self.writing = false;
        self.notice = match result {
            Ok(()) if success.is_empty() => None,
            Ok(()) => Some(Ok(success.into())),
            Err(e) => Some(Err(e)),
        };
        if self.active {
            self.read(full, cx)
        }
        cx.notify()
    }
    pub(super) fn power(
        &mut self,
        expected: Option<&str>,
        start_expected: bool,
        generation: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let (Some(id), Some(info), Some(status)) = (
            self.selected.clone(),
            self.details.as_ref(),
            self.status.as_ref(),
        ) else {
            return;
        };
        if expected != Some(id.as_str())
            || status.stopped() != start_expected
            || status.generation.as_deref() != generation
        {
            self.notice = Some(Err("服务器状态已改变，请核对当前状态再操作。".into()));
            cx.notify();
            return;
        }
        if status.mcdr.is_some() && (status.stopped() || status.state == "disconnected") {
            self.with_window(cx, move |s,w,cx|s.open_mcdr(&id,w,cx));
            return;
        }
        let start = if status.stopped() {
            if info.lineage.is_some() && !self.reviewed {
                return;
            }
            let Some(jar) = info.jar.clone() else {
                self.goto(Tab::Setup, cx);
                return;
            };
            if info.java.is_none() && info.details.version.is_none() {
                self.goto(Tab::Setup, cx);
                return;
            }
            Some(StartOptions {
                java: info.java.clone(),
                version: info.details.version.clone(),
                jar,
                reviewed: self.reviewed,
            })
        } else if matches!(status.state.as_str(), "running" | "starting") {
            None
        } else {
            return;
        };
        if !self.begin_write(cx) {
            return;
        }
        self.notice = Some(Ok(if start.is_some() {
            "正在准备启动服务器…"
        } else {
            "正在请求保存并停服… "
        }
        .trim()
        .into()));
        let task = self.runtime.spawn(super::power(
            self.service.clone(),
            self.data.clone(),
            id,
            start,
            uuid::Uuid::new_v4().simple().to_string(),
            generation.map(str::to_owned),
        ));
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| s.finish(r, "", true, cx));
        })
        .detach()
    }
    pub(super) fn send_command(&mut self, cx: &mut Context<Self>) {
        let line = self.command.read(cx).value().to_string();
        if line.trim().is_empty()
            || self.tab != Tab::Terminal
            || !self.status.as_ref().is_some_and(|s| s.state == "running")
        {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        if !self.begin_write(cx) {
            return;
        }
        let data = self.data.clone();
        let sent = line.clone();
        let server = id.clone();
        let generation=self.status.as_ref().and_then(|s|s.generation.clone());
        let task = self.runtime.spawn_blocking(move || {
            request(&data, json!({"op":"command","id":id,"generation":generation,"line":line})).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if r.is_ok() {
                    s.command_history.acknowledge(&server, sent.clone());
                    s.with_window(cx, move |s, w, cx| {
                        if s.selected.as_deref() == Some(&server)
                            && s.command.read(cx).value().as_str() == sent
                        {
                            s.command.update(cx, |v, cx| v.set_value("", w, cx));
                        }
                    });
                }
                s.finish(r, "指令已发送", false, cx)
            });
        })
        .detach()
    }
    pub(super) fn set_preference(
        &mut self,
        key: &'static str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if !self.begin_write(cx) {
            return;
        }
        let data = self.data.clone();
        let task = self.runtime.spawn_blocking(move || {
            let mut prefs: Value = rpc(&data, &id, "preferences")?;
            let automatic = key == "java" && value.is_null();
            prefs[key] = value;
            request(
                &data,
                json!({"op":"savePreferences","id":id,"preferences":prefs}),
            )?;
            if automatic {
                let saved: Prefs = rpc(&data, &id, "preferences")?;
                if saved.java.is_some() {
                    return Err("套件读回的启动设置仍指定了 Java。请刷新设置，旧套件需更新后再切换自动选择。".into());
                }
            }
            Ok(())
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let success = if key == "order" || workbench::DEFAULT_OVERVIEW.contains(&key) {
                ""
            } else {
                "启动配置已保存"
            };
            let _ = view.update(cx, |s, cx| s.finish(r, success, true, cx));
        })
        .detach()
    }
    pub(super) fn choose(&mut self, purpose: Pick, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                match purpose {
                    Pick::Java => "选择 Java 可执行文件",
                    Pick::Package => "载入已签名的服主套件",
                }
                .into(),
            ),
        });
        let target = self.selected.clone();
        let handle = self.runtime.clone();
        let data = self.data.clone();
        // Invalidate pending data reads, not a background server operation.
        if !self.begin_write(cx) {
            return;
        }
        cx.spawn(async move |view, cx| {
            let r = async {
                let choice = prompt
                    .await
                    .map_err(|_| "文件选择器已关闭".to_owned())?
                    .map_err(|e| e.to_string())?;
                let Some(path) = choice.and_then(|mut v| v.pop()) else {
                    return Ok(None);
                };
                handle
                    .spawn_blocking(move || match purpose {
                        Pick::Java => {
                            let id = target.ok_or("请选择服务器")?;
                            let mut prefs: Value = rpc(&data, &id, "preferences")?;
                            prefs["java"] = json!(path);
                            request(
                                &data,
                                json!({"op":"savePreferences","id":id,"preferences":prefs}),
                            )?;
                            Ok(Some(id))
                        }
                        Pick::Package => {
                            ylmcl_desktop_host::suite_install::install(&data, &path)?;
                            Ok(target)
                        }
                    })
                    .await
                    .map_err(|e| e.to_string())?
            }
            .await;
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match r {
                    Ok(id) => {
                        if purpose == Pick::Package {
                            s.modules.update(cx, |m, cx| m.refresh(cx))
                        }
                        if s.active {
                            s.reload_fleet(id.or_else(|| s.selected.clone()), cx)
                        }
                    }
                    Err(e) => {
                        s.notice = Some(Err(e));
                        if s.active {
                            s.read(true, cx)
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn scroll_to_tail(&self) {
        let len = self.journal.visible_len();
        if len > 0 {
            self.scroll.scroll_to_item(len - 1, ScrollStrategy::Bottom)
        }
    }
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Pick {
    Package,
    Java,
}

#[cfg(all(test, feature = "headless-ui"))]
mod projection_tests {
    use super::{Cursor, Tab, Tail, Workspace};
    use crate::file_work::FileWork;
    use gpui_kit::{
        AppContext as _, TestAppContext, px, size,
        test::{TestQueryExt, TestWindowExt},
    };
    use std::sync::Arc;
    use ylmcl_app::AppService;

    #[gpui_kit::test]
    fn terminal_renders_projected_rows_and_workshop_opens_only_the_selected_panel(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_path_buf();
        let service = Arc::new(
            AppService::new(ylmcl_app::AppConfig {
                data_dir: Some(data.clone()),
                cache: Some(data.join("cache")),
                ..Default::default()
            })
            .unwrap(),
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        cx.update(gpui_kit::init);
        let mut owner = None;
        let window = cx.open_window(size(px(1120.), px(760.)), |w, cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            let modules = cx.new(|cx| crate::modules::Modules::new(data.clone(), files, cx));
            let view = cx.new(|cx| {
                let mut workspace = Workspace::new(
                    data.clone(),
                    service.clone(),
                    runtime.handle().clone(),
                    modules,
                    w,
                    cx,
                );
                workspace.selected = Some("fixture".into());
                workspace.tab = Tab::Terminal;
                workspace
                    .journal
                    .apply(Tail {
                        cursor: Cursor {
                            generation: "test".into(),
                            offset: 2,
                        },
                        reset: true,
                        lines: vec!["玩家进入".into(), "唯一警告".into()],
                        channels: vec!["chat".into(), "warning".into()],
                        capture_error: None,
                        raw_logs: None,
                    })
                    .unwrap();
                workspace
            });
            owner = Some(view.clone());
            gpui_kit::component::Root::new(view, w, cx)
        });
        let view = owner.unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find_by_label("玩家进入").visible());
            assert!(w.find_by_label("唯一警告").visible());
            w.click("警告与报错", cx);
            w.render_frame(cx);
            assert!(w.try_find_by_label("玩家进入").is_none());
            assert!(w.find_by_label("唯一警告").visible());

            let mut workshop = super::super::workshop::Workshop::new(view.downgrade(), w);
            assert!(workshop.view(Tab::Config).is_none());
            workshop.open(
                Tab::Config,
                super::super::workshop::Binding::new(
                    data.clone(),
                    "fixture".into(),
                    "Fixture".into(),
                    runtime.handle().clone(),
                ),
                None,
                service.clone(),
                w,
                cx,
            );
            assert!(workshop.view(Tab::Config).is_some());
            assert!(workshop.view(Tab::Points).is_none());
            assert!(workshop.view(Tab::Backups).is_none());
            assert!(workshop.view(Tab::Extensions).is_none());
            assert!(workshop.view(Tab::Changes).is_none());
        })
        .unwrap();
    }
}

#[cfg(test)]
mod selection_writes {
    use super::save_selections;
    use tokio::sync::watch;

    #[test]
    fn burst_before_writer_runs_keeps_the_latest_revision_even_after_close() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("selected.json");
        let run = |destination, last| {
            let (tx, rx) = watch::channel((0, None));
            let (errors, observer) = watch::channel(None);
            for n in 1..=4096 {
                tx.send_replace((n, Some(n.to_string())));
            }
            tx.send_replace((4097, last));
            drop(tx);
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(save_selections(destination, rx, errors));
            observer.borrow().clone()
        };
        assert!(run(file.clone(), Some("selected".into())).is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#""selected""#);
        assert!(run(file.clone(), None).is_none());
        assert!(!file.exists());
        assert_eq!(
            run(tmp.path().to_owned(), Some("closed".into())).unwrap().0,
            4097
        );
    }
}
