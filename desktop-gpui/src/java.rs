//! Player runtime inventory, per-instance matching and verified release acquisition.
//! The UI never infers JVM compatibility from Minecraft version strings.
mod catalog;
pub(crate) mod policy;
mod removal;
mod view;
use crate::{
    Desktop, Page,
    disclosure::Disclosure,
    picker::{self, Choice, Confirm, Picker},
    player::Row,
};
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    *,
};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    InstanceJavaStatus, JavaDeletePreview, JavaImageType, JavaInventory, JavaRelease, JavaRuntime,
    JavaSelection,
};
#[derive(Default)]
enum Read<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}
enum InventoryAction {
    Enter,
    Scan,
    Add(PathBuf),
}
struct RuntimeField {
    picker: Picker,
    _sub: Subscription,
    paths: HashMap<String, PathBuf>,
}
pub(crate) struct Environment {
    service: Arc<AppService>,
    rt: Handle,
    owner: WeakEntity<Desktop>,
    window: AnyWindowHandle,
    rows: Vec<Row>,
    fields: HashMap<String, RuntimeField>,
    inventory: Read<Vec<JavaRuntime>>,
    status: Read<HashMap<String, InstanceJavaStatus>>,
    request: u64,
    status_request: u64,
    busy: bool,
    auto_scanned: bool,
    refresh_pending: bool,
    notice: Option<String>,
    error: Option<String>,
    show_reason: bool,
    catalog: Catalog,
    anchor: ScrollAnchor,
    anchor_focus: FocusHandle,
    visible: bool,
}
struct Catalog {
    fold: Disclosure,
    advanced: Disclosure,
    majors: Picker,
    packages: Picker,
    images: Picker,
    channels: Picker,
    major: Option<i32>,
    image: Option<JavaImageType>,
    beta: bool,
    releases: Read<Vec<JavaRelease>>,
    selected: Option<String>,
    epoch: u64,
    request: Option<tokio::task::AbortHandle>,
    jobs: HashMap<String, String>,
    logo: Arc<Image>,
    _subs: Vec<Subscription>,
}
pub(crate) fn path_text(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
    }
}
fn runtime_title(r: &JavaRuntime) -> String {
    let java = r
        .major
        .map_or_else(|| "Java".into(), |m| format!("Java {m}"));
    let vendor = r.vendor.as_deref().unwrap_or("").trim();
    if vendor.is_empty() {
        return java;
    }
    let vendor = match vendor.to_ascii_lowercase().as_str() {
        "microsoft" => "Microsoft Build of OpenJDK",
        "temurin" | "eclipse adoptium" => "Eclipse Temurin",
        _ => vendor,
    };
    format!("{java} · {vendor}")
}
fn policy_text(j: &JavaSelection) -> String {
    match j {
        JavaSelection::Auto => "跟随启动器".into(),
        JavaSelection::GameDefault => "仅此实例自动匹配".into(),
        JavaSelection::Bundled => "版本文件夹里的 Java".into(),
        JavaSelection::Range { min, max } => format!("Java {min}–{max}"),
        JavaSelection::Path { path } => path_text(path),
    }
}
fn status_label(s: &InstanceJavaStatus) -> (String, bool) {
    if s.policy_issue.is_some() {
        return ("Java 规则冲突".into(), true);
    }
    if s.configured_path.is_some() && s.runtime.is_none() {
        return (
            (if s.selection == JavaSelection::Bundled {
                "版本内 Java 不可用"
            } else {
                "指定路径不可用"
            })
            .into(),
            true,
        );
    }
    if let Some(r) = &s.runtime {
        if r.major
            .is_some_and(|m| !s.compatible_majors.is_empty() && !s.compatible_majors.contains(&m))
        {
            return ("Java 版本不匹配".into(), true);
        }
        return (
            format!(
                "当前使用 Java {}",
                r.major
                    .map(|v| v.to_string())
                    .or_else(|| r.version.clone())
                    .unwrap_or_else(|| "（版本未知）".into())
            ),
            false,
        );
    }
    (
        s.recommended_major
            .map_or_else(|| "未找到运行环境".into(), |m| format!("缺少 Java {m}")),
        true,
    )
}
impl Desktop {
    pub(crate) fn open_java(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.before_page(Page::Java, cx);
        self.leave_catalog(cx);
        self.leave_transfers(cx);
        self.set_page(Page::Java, cx);
        self.scroll.set_offset(point(px(0.), px(0.)));
        let owner = cx.weak_entity();
        if self.java.is_none() {
            self.java = Some(cx.new(|cx| {
                Environment::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    owner,
                    self.scroll.clone(),
                    w,
                    cx,
                )
            }))
        }
        let rows = self
            .shelf
            .as_ref()
            .map(|s| s.rows.clone())
            .unwrap_or_default();
        self.java.as_ref().unwrap().update(cx, |s, cx| {
            s.visible = true;
            s.window = w.window_handle();
            s.rows = rows;
            s.inventory_read(InventoryAction::Enter, cx)
        });
        cx.notify()
    }
}
impl Environment {
    fn new(
        service: Arc<AppService>,
        rt: Handle,
        owner: WeakEntity<Desktop>,
        scroll: ScrollHandle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            service,
            rt,
            owner,
            window: w.window_handle(),
            rows: vec![],
            fields: HashMap::new(),
            inventory: Read::Loading,
            status: Read::Loading,
            request: 0,
            status_request: 0,
            busy: false,
            auto_scanned: false,
            refresh_pending: false,
            notice: None,
            error: None,
            show_reason: false,
            catalog: Catalog::new(w, cx),
            anchor: ScrollAnchor::for_handle(scroll),
            anchor_focus: cx.focus_handle(),
            visible: true,
        }
    }
    pub(crate) fn rebind(&mut self, w: &Window) {
        self.window = w.window_handle()
    }
    fn navigate(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) {
        crate::navigation::after_event(self.owner.clone(), self.window, Page::Java, cx, f);
    }
    pub(crate) fn update_rows(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        self.rows = rows;
        if self.visible && matches!(self.inventory, Read::Ready(_)) {
            self.read_status(cx)
        }
    }
    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        for f in self.fields.values() {
            f.picker.update(cx, |p, cx| p.close(cx))
        }
        for p in [
            &self.catalog.majors,
            &self.catalog.images,
            &self.catalog.channels,
            &self.catalog.packages,
        ] {
            p.update(cx, |p, cx| p.close(cx))
        }
    }
    fn with_window(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let view = cx.weak_entity();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| view.update(cx, |s, cx| f(s, w, cx)));
        })
    }
    fn inventory_read(&mut self, action: InventoryAction, cx: &mut Context<Self>) {
        if self.busy {
            self.refresh_pending |= matches!(action, InventoryAction::Enter);
            return;
        }
        self.refresh_pending = false;
        self.request += 1;
        let epoch = self.request;
        self.busy = true;
        self.error = None;
        self.show_reason = false;
        let svc = self.service.clone();
        let first = matches!(action, InventoryAction::Enter);
        let scan = matches!(action, InventoryAction::Scan);
        let adding = matches!(action, InventoryAction::Add(_));
        let discover = first && !self.auto_scanned;
        let task = self.rt.spawn(async move {
            let mut discovered = false;
            let inventory = match action {
                InventoryAction::Enter => {
                    let r = svc.java_inventory(false).await?;
                    if discover && !r.runtimes.iter().any(|r| r.available) {
                        discovered = true;
                        svc.discover_java().await?
                    } else {
                        r
                    }
                }
                InventoryAction::Scan => svc.java_inventory(true).await?,
                InventoryAction::Add(p) => svc.add_java(p).await?,
            };
            Ok::<_, ylmcl_contract::CommandError>((inventory, discovered))
        });
        cx.spawn(async move |v, cx| {
            let result = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.request != epoch {
                    return;
                }
                s.busy = false;
                match result {
                    Ok((
                        JavaInventory {
                            mut runtimes,
                            failures,
                        },
                        discovered,
                    )) => {
                        s.auto_scanned |= discovered || scan;
                        runtimes.retain(|r| r.available);
                        runtimes.sort_by(|a, b| {
                            b.major.cmp(&a.major).then_with(|| a.path.cmp(&b.path))
                        });
                        if !first || discovered && failures > 0 {
                            s.notice = Some(if scan || discovered {
                                format!(
                                    "找到 {} 个可用环境{}",
                                    runtimes.len(),
                                    if failures == 0 {
                                        "。".into()
                                    } else {
                                        format!("，{failures} 个未通过探测。")
                                    }
                                )
                            } else if adding {
                                "已添加 Java。".into()
                            } else {
                                "已删除 Java。".into()
                            })
                        }
                        s.inventory = Read::Ready(runtimes);
                        s.read_status(cx);
                    }
                    Err(e) => {
                        if first || scan {
                            s.inventory = Read::Failed(e);
                            s.status = Read::Loading
                        } else {
                            s.error = Some(e)
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn read_status(&mut self, cx: &mut Context<Self>) {
        self.status_request += 1;
        let epoch = self.status_request;
        let svc = self.service.clone();
        let task = self
            .rt
            .spawn(async move { svc.instance_java_statuses(None).await });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.status_request != epoch {
                    return;
                }
                s.status = match r {
                    Ok(list) => Read::Ready(
                        list.into_iter()
                            .map(|r| (r.instance_id.clone(), r))
                            .collect(),
                    ),
                    Err(e) => Read::Failed(e),
                };
                s.with_window(cx, |s, w, cx| s.sync_fields(w, cx));
                cx.notify()
            });
        })
        .detach();
    }
    fn sync_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Read::Ready(rs), Read::Ready(statuses)) = (&self.inventory, &self.status) else {
            return;
        };
        self.fields.retain(|k, _| statuses.contains_key(k));
        for row in &self.rows {
            let id = &row.instance.id;
            let Some(status) = statuses.get(id) else {
                continue;
            };
            let field = self.fields.entry(id.clone()).or_insert_with(|| {
                let picker = picker::new(w, cx);
                let id = id.clone();
                let sub = cx.subscribe(&picker, move |s, _, Confirm(key): &Confirm, cx| {
                    s.set_java(&id, key, cx)
                });
                RuntimeField {
                    picker,
                    _sub: sub,
                    paths: HashMap::new(),
                }
            });
            let mut choices = vec![Choice::new("auto", "跟随启动器", "使用启动器的默认规则")];
            field.paths.clear();
            let mut selected = "auto".to_owned();
            if !matches!(
                status.selection,
                JavaSelection::Auto | JavaSelection::Path { .. }
            ) {
                choices.push(Choice::new(
                    "policy",
                    policy_text(&status.selection),
                    "此实例的设置",
                ));
                selected = "policy".into()
            }
            let mut runtimes = rs.iter().collect::<Vec<_>>();
            if let Some(r) = &status.runtime
                && !rs.iter().any(|x| x.path == r.path)
            {
                runtimes.push(r)
            }
            for (i, r) in runtimes.iter().enumerate() {
                let k = format!("runtime-{i}");
                let label = format!(
                    "{} · {}{}",
                    runtime_title(r),
                    r.version.as_deref().unwrap_or("未知版本"),
                    if r.major.is_some_and(|m| !status.compatible_majors.is_empty()
                        && !status.compatible_majors.contains(&m))
                    {
                        " · 不匹配"
                    } else {
                        ""
                    }
                );
                choices.push(Choice::new(&k, label, path_text(&r.path)));
                field.paths.insert(k.clone(), r.path.clone());
                if matches!(status.selection, JavaSelection::Path { .. })
                    && status.runtime.as_ref().is_some_and(|x| x.path == r.path)
                {
                    selected = k
                }
            }
            if matches!(status.selection, JavaSelection::Path { .. }) && status.runtime.is_none() {
                choices.push(Choice::new(
                    "unavailable",
                    "已设路径不可用",
                    status
                        .configured_path
                        .as_deref()
                        .map(path_text)
                        .unwrap_or_default(),
                ));
                selected = "unavailable".into()
            }
            picker::sync(&field.picker, choices, Some(&selected), w, cx);
        }
        cx.notify()
    }
    fn set_java(&mut self, id: &str, key: &str, cx: &mut Context<Self>) {
        if self.busy || matches!(key, "policy" | "unavailable") {
            return;
        }
        let path = if key == "auto" {
            None
        } else {
            let Some(p) = self.fields.get(id).and_then(|f| f.paths.get(key)).cloned() else {
                return;
            };
            Some(p)
        };
        self.busy = true;
        self.error = None;
        let svc = self.service.clone();
        let id = id.to_owned();
        let t = self
            .rt
            .spawn(async move { svc.set_instance_java(id, path).await });
        cx.spawn(async move |v, cx| {
            let r = t
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(()) => s.notice = Some("已更新实例的 Java。".into()),
                    Err(e) => s.error = Some(e),
                }
                s.read_status(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn choose_java(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Java 可执行文件".into()),
        });
        cx.spawn(async move |v, cx| {
            let r = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(Some(p)) => {
                        if let Some(path) = p.into_iter().next() {
                            s.inventory_read(InventoryAction::Add(path), cx)
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn runtime_action(&mut self, path: PathBuf, remove: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let svc = self.service.clone();
        let task = self.rt.spawn(async move {
            if remove {
                svc.java_delete_preview(path).await.map(Ok)
            } else {
                svc.java_executable(path).await.map(Err)
            }
        });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(Ok(preview)) => {
                        if s.visible {
                            s.with_window(cx, move |s, w, cx| s.confirm_remove(preview, w, cx))
                        }
                    }
                    Ok(Err(path)) => cx.reveal_path(&path),
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
