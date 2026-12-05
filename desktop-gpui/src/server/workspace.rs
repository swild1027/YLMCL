use super::*;
use crate::picker::{self, Choice, Confirm, Picker};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::time::Duration;
use tokio::runtime::Handle;

#[derive(Clone, Copy, PartialEq, Eq)]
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
}
pub struct ToPlayer;
impl EventEmitter<ToPlayer> for Workspace {}
pub struct Workspace {
    pub(super) data: PathBuf,
    pub(super) service: Arc<AppService>,
    pub(super) runtime: Handle,
    window: AnyWindowHandle,
    pub(super) rows: Vec<ServerRow>,
    pub(super) selected: Option<String>,
    pub(super) selector: Picker,
    pub(super) details: Option<ContextInfo>,
    pub(super) status: Option<Status>,
    pub(super) journal: Journal,
    pub(super) tab: Tab,
    pub(super) linked: Option<Value>,
    pub(super) workshop: Option<super::workshop::Workshop>,
    saved_workshops: std::collections::HashMap<String, super::workshop::Workshop>,
    pub(super) players: Option<Entity<super::players::Players>>,
    pub(super) duty: Entity<super::duty::Duty>,
    pub(super) command: Entity<InputState>,
    pub(super) filter: Entity<InputState>,
    pub(super) jar_picker: Picker,
    pub(super) evidence: Option<(Vec<Line>, usize)>,
    pub(super) reviewed: bool,
    pub(super) follow: bool,
    pub(super) channel: Option<&'static str>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) emblem: Arc<Image>,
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
    positions: tokio::sync::mpsc::UnboundedSender<(
        String,
        tokio::sync::oneshot::Sender<Result<(), String>>,
    )>,
    _subscriptions: Vec<Subscription>,
}
impl Workspace {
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
        let a = cx.subscribe(&selector, |s, _, e: &Confirm, cx| {
            let Confirm(id) = e;
            if !s.writing {
                let id = Some(id.clone());
                s.with_window(cx, move |s, w, cx| s.change_selection(id, w, cx))
            }
        });
        let b = cx.subscribe(&filter, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        });
        let c = cx.subscribe(&command, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                s.send_command(cx)
            }
        });
        let d = cx.subscribe(&jar_picker, |s, _, e: &Confirm, cx| {
            let Confirm(jar) = e;
            s.set_preference("jar", json!(jar), cx)
        });
        let path = data.join("native-desktop/operator-selection.json");
        let (positions, mut rx) = tokio::sync::mpsc::unbounded_channel::<(
            String,
            tokio::sync::oneshot::Sender<Result<(), String>>,
        )>();
        runtime.spawn(async move {
            while let Some((id, ack)) = rx.recv().await {
                let path = path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    ylmcl_storage::write_atomic_blocking(
                        path,
                        serde_json::to_vec(&id)
                            .map_err(|e| e.to_string())?
                            .as_slice(),
                    )
                    .map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
                let _ = ack.send(result);
            }
        });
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
            data,
            service,
            runtime,
            window: w.window_handle(),
            rows: vec![],
            selected: None,
            selector,
            details: None,
            status: None,
            journal: Default::default(),
            tab: Tab::Overview,
            command,
            filter,
            jar_picker,
            evidence: None,
            reviewed: false,
            follow: true,
            channel: None,
            scroll: UniformListScrollHandle::new(),
            modules,
            emblem: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../frontend/src/assets/covers/command_block.png").to_vec(),
            )),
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
            _subscriptions: vec![a, b, c, d, link_sub],
        }
    }
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(work) = &self.workshop {
            work.suspend(cx)
        }
        for picker in [&self.selector, &self.jar_picker] {
            picker.update(cx, |p, cx| p.close(cx))
        }
        self.active = false;
        self.timer = None;
        if let Some(read) = self.read_request.take() {
            read.abort()
        }
        self.ticket += 1;
        self.loading = false;
    }
    pub fn enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.active = true;
        self.window = w.window_handle();
        self.status = None;
        if self.writing {
            return;
        }
        self.reload_fleet(self.selected.clone(), cx);
        if self.workshop.is_some()
            && matches!(
                self.tab,
                Tab::Config | Tab::Changes | Tab::Extensions | Tab::Points | Tab::Backups
            )
        {
            self.goto(self.tab, cx)
        }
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
                        s.first = false;
                        s.rows = rows;
                        s.with_window(cx, move |s, w, cx| {
                            if s.ticket != key {
                                return;
                            }
                            let choices = super::fleet_choices(&s.rows);
                            picker::sync(&s.selector, choices, selected.as_ref(), w, cx);
                            s.change_selection(selected, w, cx);
                            if missing {
                                s.notice =
                                    Some(Err("上次选择的服务器已不在清单中，请重新选择".into()));
                                cx.notify()
                            }
                        });
                    }
                    Err(e) => {
                        s.rows.clear();
                        s.selected = None;
                        s.details = None;
                        s.status = None;
                        s.journal = Default::default();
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
        let changed = self.selected != id;
        if changed {
            if let Some(id) = &id {
                let owner = id.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                if self.positions.send((id.clone(), tx)).is_ok() {
                    cx.spawn(async move |v, cx| {
                        let result = rx.await.map_err(|e| e.to_string()).and_then(|r| r);
                        if let Err(error) = result {
                            let _ = v.update(cx, |s, cx| {
                                if s.selected.as_ref() == Some(&owner) {
                                    s.notice = Some(Err(format!("未保存本次选服：{error}")));
                                    cx.notify()
                                }
                            });
                        }
                    })
                    .detach()
                }
            }
            if let (Some(key), Some(work)) = (self.selected.take(), self.workshop.take()) {
                work.suspend(cx);
                self.saved_workshops.insert(key, work);
            }
            self.workshop = id.as_ref().and_then(|key| self.saved_workshops.remove(key));
            self.players = None;
            self.selected = id;
            self.tab = Tab::Overview;
            self.evidence = None;
            self.details = None;
            self.status = None;
            self.journal = Default::default();
            self.reviewed = false;
            self.notice = None;
            self.read_error = None;
            self.command.update(cx, |i, cx| i.set_value("", w, cx));
            self.filter.update(cx, |i, cx| i.set_value("", w, cx));
            self.scroll = UniformListScrollHandle::new();
        }
        self.read(true, cx)
    }
    fn read(&mut self, full: bool, cx: &mut Context<Self>) {
        let ticket = self.next_read();
        if !self.active || self.writing {
            self.loading = false;
            return;
        }
        let Some(row) = self.selected_row() else {
            self.loading = false;
            cx.notify();
            return;
        };
        if row.provider.is_some() {
            self.loading = false;
            cx.notify();
            return;
        }
        let id = row.id.clone();
        let data = self.data.clone();
        let cursor = self.journal.cursor.clone();
        self.loading = full && self.details.is_none();
        let task = self.run_read(move || {
            let detail = full.then(|| context(&data, &id));
            let live = observe(&data, &id, cursor);
            Ok((detail, live))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if !s.active || s.ticket != ticket {
                    return;
                }
                s.loading = false;
                let (info, live) = match result {
                    Ok(v) => v,
                    Err(e) => {
                        s.read_error = Some(e.to_string());
                        s.status = None;
                        cx.notify();
                        return;
                    }
                };
                s.read_error = None;
                if let Some(info) = info {
                    match info {
                        Ok(info) => {
                            let jars = info
                                .details
                                .jars
                                .iter()
                                .map(|jar| Choice::new(jar, jar, ""))
                                .collect();
                            let selected = info.jar.clone();
                            s.details = Some(info);
                            s.with_window(cx, move |s, w, cx| {
                                if s.ticket == ticket {
                                    picker::sync(&s.jar_picker, jars, selected.as_ref(), w, cx);
                                    cx.notify()
                                }
                            });
                        }
                        Err(e) => {
                            s.read_error = Some(e);
                            s.details = None
                        }
                    }
                }
                let mut phase_changed = false;
                match live.and_then(|(status, tail)| {
                    s.journal.apply(tail).map(|changed| (status, changed))
                }) {
                    Ok((status, changed)) => {
                        phase_changed = s.status.as_ref().is_some_and(|a| {
                            a.state != status.state || a.generation != status.generation
                        });
                        s.status = Some(status);
                        if changed && s.follow && s.tab == Tab::Terminal {
                            s.scroll_to_tail(cx)
                        }
                    }
                    Err(e) => {
                        s.status = None;
                        s.read_error = Some(e);
                        s.journal.cursor = None
                    }
                }
                s.schedule(phase_changed || s.details.is_none(), cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn schedule(&mut self, full: bool, cx: &mut Context<Self>) {
        if !self.active || self.selected.is_none() || self.writing {
            return;
        }
        let delay = if self.read_error.is_some() {
            4000
        } else {
            match self.status.as_ref().map(|s| s.state.as_str()) {
                Some("starting" | "stopping") => 450,
                Some("running") => 1000,
                _ => 4000,
            }
        };
        let timer = cx.background_executor().timer(Duration::from_millis(delay));
        let ticket = self.ticket;
        self.timer = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |s, cx| {
                if s.active && s.ticket == ticket {
                    s.read(full, cx)
                }
            });
        }));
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
        let start = if status.stopped() {
            if info.lineage.is_some() && !self.reviewed {
                return;
            }
            let Some(jar) = info.jar.clone() else {
                self.tab = Tab::Setup;
                cx.notify();
                return;
            };
            if info.java.is_none() && info.details.version.is_none() {
                self.tab = Tab::Setup;
                cx.notify();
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
        let task = self.runtime.spawn_blocking(move || {
            request(&data, json!({"op":"command","id":id,"line":line})).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if r.is_ok() {
                    s.with_window(cx, move |s, w, cx| {
                        if s.command.read(cx).value().as_str() == sent {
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
            prefs[key] = value;
            request(
                &data,
                json!({"op":"savePreferences","id":id,"preferences":prefs}),
            )
            .map(drop)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| s.finish(r, "启动配置已保存", true, cx));
        })
        .detach()
    }
    pub(super) fn choose(&mut self, purpose: Pick, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: purpose != Pick::Folder,
            directories: purpose == Pick::Folder,
            multiple: false,
            prompt: Some(
                match purpose {
                    Pick::Java => "选择 Java 可执行文件",
                    Pick::Folder => "选择本机服务器目录",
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
                        Pick::Folder => {
                            let row: ServerRow = decode(
                                request(&data, json!({"op":"register","root":path}))?,
                                "register",
                            )?;
                            Ok(Some(row.id))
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
    pub(super) fn visible_lines(&self, cx: &App) -> Vec<(usize, Line)> {
        let q = self.filter.read(cx).value().to_lowercase();
        self.journal
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                self.channel.is_none_or(|c| l.channel.as_ref() == c)
                    && (q.is_empty() || l.text.to_lowercase().contains(&q))
            })
            .map(|(ix, l)| (ix, l.clone()))
            .collect()
    }
    pub(super) fn scroll_to_tail(&self, cx: &App) {
        let len = self.visible_lines(cx).len();
        if len > 0 {
            self.scroll.scroll_to_item(len - 1, ScrollStrategy::Bottom)
        }
    }
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Pick {
    Package,
    Folder,
    Java,
}
