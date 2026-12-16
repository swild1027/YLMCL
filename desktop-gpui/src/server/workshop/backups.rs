use super::*;
use crate::{
    disclosure::Disclosure,
    picker::{self, Choice, Confirm, Field, Picker},
};
use gpui_kit::{
    base::TestSupportExt as _,
    component::{WindowExt, checkbox::Checkbox},
};
use std::collections::BTreeMap;
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    id: String,
    created_at: u64,
    count: u64,
    trigger: Option<String>,
    format: Option<String>,
}
impl Backup {
    fn full(&self) -> bool {
        !self.id.ends_with("-config") && matches!(self.format.as_deref(), None | Some("full-v1"))
    }
    fn scope(&self) -> &'static str {
        if self.full() {
            "完整快照"
        } else {
            "局部留底"
        }
    }
}
#[derive(Deserialize)]
struct Member {
    path: String,
    sha256: String,
    category: String,
}
#[derive(Deserialize)]
struct Inventory {
    total: usize,
    rows: Vec<Member>,
    next: Option<usize>,
    counts: BTreeMap<String, u64>,
    external: Vec<materials::Material>,
    checked: Option<materials::Proof>,
}
#[derive(Deserialize)]
struct CopyRow {
    id: String,
    name: String,
    root: String,
    run: Option<super::super::TrialRun>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rollback {
    token: String,
    count: u64,
    targets: Vec<String>,
    by_scope: Option<Counts>,
    #[serde(default)]
    preserves_player_ledgers: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
struct Counts {
    world: u64,
    config: u64,
}

impl Rollback {
    fn check(&self, world: bool, config: bool) -> Result<(), String> {
        if self.token.is_empty()
            || self.targets.len() as u64 > self.count
            || (self.count > 0 && self.targets.is_empty())
            || self.by_scope.is_some_and(|n| {
                n.world.checked_add(n.config) != Some(self.count)
                    || !world && n.world > 0
                    || !config && n.config > 0
            })
        {
            return Err("恢复清单和所选范围不一致。未执行，请刷新备份。".into());
        }
        Ok(())
    }

    fn action(&self) -> String {
        match self.by_scope {
            Some(Counts {
                world: 0,
                config: n,
            }) => format!("仅恢复配置与模组 {n} 处"),
            Some(Counts {
                world: n,
                config: 0,
            }) => format!("仅恢复地图 {n} 处"),
            _ => format!("按清单恢复 {} 处", self.count),
        }
    }
}

fn verified_restore(
    result: &Value,
    backup: &str,
    total: u64,
    scopes: Option<Counts>,
) -> Result<String, String> {
    let actual = result
        .get("byScope")
        .map(|v| serde_json::from_value::<Counts>(v.clone()));
    if result["backupId"] != backup
        || result["count"].as_u64() != Some(total)
        || matches!(actual, Some(Err(_)))
        || actual.and_then(Result::ok) != scopes
        || !matches!(
            result.get("safetyBackupId"),
            Some(Value::Null | Value::String(_))
        )
    {
        return Err(
            "恢复回执与预览不一致，结果待核对。请查看时间轴和服务器文件，暂勿重复操作。".to_owned(),
        );
    }
    let detail = if result["safetyBackupId"].is_string() {
        "恢复前的相关内容已在时间轴留底。"
    } else {
        "本次未替换既有内容，未创建安全备份。"
    };
    let scope = match scopes {
        Some(Counts {
            world: 0,
            config: n,
        }) => format!("已恢复配置与模组 {n} 处，地图未改动。"),
        Some(Counts {
            world: n,
            config: 0,
        }) => format!("已恢复地图 {n} 处，配置与模组未改动。"),
        Some(n) => format!("已恢复地图 {} 处、配置与模组 {} 处。", n.world, n.config),
        None => format!("已按清单恢复 {total} 处。"),
    };
    Ok(format!("{scope}{detail}"))
}
const CATEGORIES: [(&str, &str); 7] = [
    ("", "全部文件"),
    ("world", "世界和玩家数据"),
    ("core", "核心和加载器"),
    ("plugin", "插件和模组"),
    ("config", "配置"),
    ("pluginData", "插件自有数据"),
    ("other", "其他文件"),
];
fn trigger(k: Option<&str>) -> &str {
    match k {
        Some("manual") => "手动备份",
        Some("beforeMaintenance") => "维护前备份",
        Some("beforeWorldRollback") => "地图恢复前",
        Some("beforeConfigRollback") => "配置恢复前",
        Some("beforeRollback") => "局部恢复前",
        _ => "历史备份",
    }
}
pub(in crate::server) struct Archive {
    b: Binding,
    owner: WeakEntity<Workspace>,
    items: Option<Vec<Backup>>,
    selected: Option<String>,
    load_error: Option<String>,
    loading: bool,
    writing: bool,
    notice: Option<Result<String, String>>,
    seq: u64,
    inventory_seq: u64,
    member_scroll: UniformListScrollHandle,
    inventory: Option<Inventory>,
    inventory_busy: bool,
    inventory_error: Option<String>,
    member: Option<String>,
    text: Option<String>,
    materials: materials::Materials,
    bookmarks: bookmarks::Bookmarks,
    q: Entity<InputState>,
    category: Picker,
    category_id: String,
    trials: Disclosure,
    copy_notice: Option<Result<String, String>>,
    copy_query: u64,
    copies: Option<Result<Vec<CopyRow>, String>>,
    extract: Disclosure,
    destination: Entity<InputState>,
    copy_root: Entity<InputState>,
    copy_port: Entity<InputState>,
    _subs: Vec<Subscription>,
}
impl Archive {
    fn subscriptions(
        q: &Entity<InputState>,
        category: &Picker,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(category, w, |s, _, Confirm(k): &Confirm, w, cx| {
                s.category_id = k.clone();
                s.files(0, w, cx)
            }),
            cx.subscribe_in(q, w, |s, _, e: &InputEvent, w, cx| {
                if matches!(e, InputEvent::Change) {
                    s.files(0, w, cx)
                }
            }),
        ]
    }
    pub(super) fn rebind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self._subs = Self::subscriptions(&self.q, &self.category, w, cx);
        self.seq += 1;
        self.inventory_seq += 1;
        self.loading = false;
        self.inventory_busy = false;
        self.text = None;
    }

    pub(super) fn new(
        b: Binding,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let q = cx.new(|cx| InputState::new(w, cx).placeholder("例如 server.properties"));
        let category = picker::new(w, cx);
        let subs = Self::subscriptions(&q, &category, w, cx);
        Self {
            b,
            owner,
            items: None,
            selected: None,
            load_error: None,
            loading: false,
            writing: false,
            notice: None,
            seq: 0,
            inventory_seq: 0,
            member_scroll: UniformListScrollHandle::new(),
            inventory: None,
            inventory_busy: false,
            inventory_error: None,
            member: None,
            text: None,
            materials: materials::Materials::new(w, cx),
            bookmarks: bookmarks::Bookmarks::new(w, cx),
            q,
            category,
            category_id: String::new(),
            trials: Default::default(),
            copy_notice: None,
            copy_query: 0,
            copies: None,
            extract: Default::default(),
            destination: cx
                .new(|cx| InputState::new(w, cx).placeholder("完整提取到未占用的新目录")),
            copy_root: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动创建新目录")),
            copy_port: cx.new(|cx| InputState::new(w, cx).placeholder("自动分配")),
            _subs: subs,
        }
    }
    pub(in crate::server) fn target(&mut self, id: String) {
        self.selected = Some(id)
    }
    fn stopped(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|o| {
            let s = o.read(cx);
            s.selected.as_deref() == Some(&self.b.id)
                && s.status.as_ref().is_some_and(|s| s.stopped())
        })
    }
    pub(in crate::server) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.seq += 1;
        let seq = self.seq;
        self.loading = true;
        self.load_error = None;
        let b = self.b.clone();
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Vec<Backup>>("backups", json!({})).await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if s.seq != seq {
                        return;
                    }
                    s.loading = false;
                    match r {
                        Ok(list) => {
                            let want = s
                                .selected
                                .clone()
                                .or_else(|| list.first().map(|b| b.id.clone()));
                            s.items = Some(list);
                            if let Some(id) = want {
                                s.select(id, w, cx)
                            }
                        }
                        Err(e) => {
                            s.items = None;
                            s.load_error = Some(e)
                        }
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn select(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let changed = self.selected.as_ref() != Some(&id);
        self.selected = Some(id.clone());
        self.text = None;
        self.member = None;
        self.inventory = None;
        if changed {
            self.materials.reset(w, cx)
        }
        self.copies = None;
        if changed {
            self.copy_notice = None;
            self.category_id.clear();
            self.q.update(cx, |i, cx| i.set_value("", w, cx));
            for i in [&self.destination, &self.copy_port, &self.copy_root] {
                i.update(cx, |i, cx| i.set_value("", w, cx))
            }
        }
        if self
            .items
            .as_ref()
            .is_some_and(|bs| bs.iter().any(|b| b.id == id))
        {
            self.files(0, w, cx);
            if self.trials.open() {
                self.read_copies(cx)
            }
        }
        cx.notify()
    }
    fn files(&mut self, offset: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.inventory_seq += 1;
        let seq = self.inventory_seq;
        self.inventory_busy = true;
        self.inventory_error = None;
        let query = self.q.read(cx).value().to_string();
        let category = self.category_id.clone();
        let b = self.b.clone();
        let win = w.window_handle();
        if offset == 0 {
            self.member_scroll = UniformListScrollHandle::new();
            self.inventory = None;
            self.member = None;
            self.text = None
        }
        cx.spawn(async move |v, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(145))
                .await;
            if !v
                .read_with(cx, |s, _| s.inventory_seq == seq)
                .unwrap_or(false)
            {
                return;
            }
            let r = b
                .get::<Inventory>(
                    "backupInventory",
                    json!({"backupId":id,"query":query,"category":category,"offset":offset}),
                )
                .await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if s.inventory_seq != seq || s.selected.as_ref() != Some(&id) {
                        return;
                    }
                    s.inventory_busy = false;
                    match r {
                        Err(e) => s.inventory_error = Some(e),
                        Ok(mut page) => {
                            if offset > 0
                                && let Some(prev) = s.inventory.take()
                            {
                                let mut rows = prev.rows;
                                rows.append(&mut page.rows);
                                page.rows = rows
                            }
                            picker::sync(
                                &s.category,
                                CATEGORIES
                                    .into_iter()
                                    .map(|(k, l)| {
                                        Choice::new(
                                            k,
                                            l,
                                            page.counts
                                                .get(k)
                                                .map(ToString::to_string)
                                                .unwrap_or_default(),
                                        )
                                    })
                                    .collect(),
                                Some(&s.category_id),
                                w,
                                cx,
                            );
                            s.inventory = Some(page)
                        }
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn read_copies(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.copy_query += 1;
        let query = self.copy_query;
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<Vec<CopyRow>>("trialCopies", json!({"backupId":id}))
                .await;
            let _ = v.update(cx, |s, cx| {
                if s.copy_query == query && s.selected.as_ref() == Some(&id) {
                    s.copies = Some(r);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn preview_file(&mut self, cx: &mut Context<Self>) {
        if self.text.take().is_some() {
            cx.notify();
            return;
        }
        let (Some(id), Some(file)) = (self.selected.clone(), self.member.clone()) else {
            return;
        };
        let b = self.b.clone();
        let seq = self.inventory_seq;
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<String>("previewBackupFile", json!({"backupId":id,"file":file}))
                .await;
            let _ = v.update(cx, |s, cx| {
                if s.inventory_seq == seq
                    && s.selected.as_ref() == Some(&id)
                    && s.member.as_ref() == Some(&file)
                {
                    match r {
                        Ok(text) => s.text = Some(text),
                        Err(e) => s.notice = Some(Err(e)),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn save_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(file)) = (self.selected.clone(), self.member.clone()) else {
            return;
        };
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择另存目录".into()),
        });
        let win = w.window_handle();
        cx.spawn(async move|v,cx|{let res=prompt.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.to_string()));let _=win.update(cx,|_,w,cx|v.update(cx,|s,cx|{if s.selected.as_ref()!=Some(&id)||s.member.as_ref()!=Some(&file){return}match res{Ok(Some(ps))=>if let(Some(dir),Some(name))=(ps.first(),std::path::Path::new(&file).file_name()){s.mutate("saveBackupFile",json!({"backupId":id,"file":file,"destination":dir.join(name),"requestId":intent()}),"已核对并另存。原服未改动。",w,cx)},Ok(None)=>{},Err(e)=>{s.notice=Some(Err(e));cx.notify()}}}));}).detach();
    }
    fn mutate(
        &mut self,
        op: &'static str,
        args: Value,
        label: &'static str,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.writing {
            return;
        }
        self.writing = true;
        if op == "clone" {
            self.copy_notice = Some(Ok("正在从备份创建副本…".into()));
        } else {
            self.notice = Some(Ok("正在等待操作完成…".into()));
        }
        let b = self.b.clone();
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>(op, args).await;
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                let notice = Some(r.map(|_| label.into()));
                if op == "clone" {
                    s.copy_notice = notice;
                    s.read_copies(cx);
                } else {
                    s.notice = notice;
                }
                cx.notify()
            });
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| match op {
                    "saveMaterial" => s.files(0, w, cx),
                    "backup" => s.load(w, cx),
                    _ => {}
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn make_copy(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(id) = &self.selected else { return };
        let mut args = json!({"backupId":id,"requestId":intent()});
        let root = self.copy_root.read(cx).value();
        let port = self.copy_port.read(cx).value();
        if !root.trim().is_empty() {
            args["destination"] = root.trim().into()
        }
        if !port.trim().is_empty() {
            match port.trim().parse::<u16>() {
                Ok(n) if n > 0 => args["port"] = n.into(),
                _ => {
                    self.copy_notice = Some(Err("请输入 1–65535 的测试服端口。".into()));
                    cx.notify();
                    return;
                }
            }
        }
        self.mutate(
            "clone",
            args,
            "测试副本已创建，处于离线状态。原服务器未改动。",
            w,
            cx,
        )
    }
    fn restore(&mut self, backup: Backup, w: &mut Window, cx: &mut Context<Self>) {
        if !self.stopped(cx) {
            return;
        }
        let bind = self.b.clone();
        let owner = cx.weak_entity();
        let win = w.window_handle();
        let role = self
            .owner
            .upgrade()
            .and_then(|o| {
                o.read(cx).details.as_ref().map(|info| {
                    if info.lineage.is_some() {
                        "测试副本"
                    } else {
                        "正式服"
                    }
                })
            })
            .unwrap_or("本机服务器");
        let form = cx.new(|_| Restore {
            role,
            b: bind,
            owner,
            backup,
            world: false,
            config: false,
            seq: 0,
            result: None,
            note: None,
            working: false,
            loading: false,
            win,
            receipt: intent(),
        });
        w.open_dialog(cx, move |d, w, cx| {
            let allow = !form.read(cx).working;
            d.centered()
                .w((w.viewport_size().width - px(36.)).min(px(604.)))
                .title("核对恢复内容")
                .overlay_closable(allow)
                .keyboard(allow)
                .close_button(allow)
                .child(form.clone())
        })
    }
}
struct Restore {
    role: &'static str,
    b: Binding,
    owner: WeakEntity<Archive>,
    backup: Backup,
    world: bool,
    config: bool,
    seq: u64,
    result: Option<Rollback>,
    note: Option<String>,
    working: bool,
    loading: bool,
    win: AnyWindowHandle,
    receipt: String,
}
impl Restore {
    fn approved_plan(&self) -> Option<&Rollback> {
        self.result
            .as_ref()
            .filter(|p| p.count > 0 && (!self.config || p.preserves_player_ledgers))
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.result = None;
        self.note = None;
        self.receipt = intent();
        let seq = self.seq;
        let scope = json!({"world":self.world,"config":self.config});
        self.loading = self.world || self.config;
        if !self.loading {
            cx.notify();
            return;
        }
        let b = self.b.clone();
        let id = self.backup.id.clone();
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<Rollback>("previewRollback", json!({"backupId":id,"scope":scope}))
                .await;
            let _ = v.update(cx, |s, cx| {
                if s.seq == seq {
                    s.loading = false;
                    match r.and_then(|plan| {
                        plan.check(s.world, s.config)?;
                        Ok(plan)
                    }) {
                        Ok(plan) => s.result = Some(plan),
                        Err(e) => s.note = Some(e),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some((token, total, by_scope)) = self
            .approved_plan()
            .map(|plan| (plan.token.clone(), plan.count, plan.by_scope))
        else {
            return;
        };
        let still_target = self.owner.upgrade().is_some_and(|s| {
            let s = s.read(cx);
            s.selected.as_ref() == Some(&self.backup.id) && s.stopped(cx)
        });
        if !still_target {
            self.result = None;
            self.note = Some("当前服务器或备份已变化，请取消并重新预览。".into());
            cx.notify();
            return;
        }
        self.working = true;
        let backup_id = self.backup.id.clone();
        let args = json!({"backupId":self.backup.id,"scope":{"world":self.world,"config":self.config},"planToken":token,"requestId":self.receipt});
        let b = self.b.clone();
        let owner = self.owner.clone();
        let win = self.win;
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>("restoreScoped", args).await;
            let _ = win.update(cx, |_, w, cx| match r {
                Ok(r) => {
                    let verified = verified_restore(&r, &backup_id, total, by_scope);
                    if let Err(note) = verified {
                        let _ = v.update(cx, |s, cx| {
                            s.working = false;
                            s.result = None;
                            s.note = Some(note);
                            cx.notify()
                        });
                        return;
                    }
                    w.close_dialog(cx);
                    let _ = owner.update(cx, |s, cx| {
                        s.notice = Some(verified);
                        s.load(w, cx)
                    });
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.working = false;
                        s.note = Some(e);
                        cx.notify()
                    });
                }
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Restore {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = crate::ui::column()
            .gap_3()
            .id("rollback-scope")
            .max_h((w.viewport_size().height - px(210.)).max(px(169.)))
            .overflow_y_scroll()
            .pr_2()
            .child(
                crate::ui::row()
                    .child(crate::ui::tag(self.role, cx.theme().primary))
                    .child(crate::ui::section(self.b.caption.clone()).truncate()),
            )
            .child(quiet(
                format!(
                    "{} · 备份于 {}",
                    self.backup.scope(),
                    moment(self.backup.created_at)
                ),
                cx,
            ))
            .child(
                Checkbox::new("restore-world")
                    .label("地图区块、实体和兴趣点")
                    .checked(self.world)
                    .disabled(self.working || !self.backup.full())
                    .on_click(cx.listener(|s, v, _, cx| {
                        s.world = *v;
                        s.preview(cx)
                    })),
            )
            .child(quiet(
                if self.backup.full() {
                    "保留玩家背包和进度。已经取走的物品可能同时出现在旧箱子与当前背包中。"
                } else {
                    "这份局部留底没有地图数据。"
                },
                cx,
            ))
            .child(
                Checkbox::new("restore-config")
                    .label("服务器配置与模组")
                    .checked(self.config)
                    .disabled(self.working)
                    .on_click(cx.listener(|s, v, _, cx| {
                        s.config = *v;
                        s.preview(cx)
                    })),
            )
            .child(quiet(
                "包括符合范围的服务端配置、模组文件和部分插件配置。以本次预览清单为准。",
                cx,
            ));
        if self.config
            && self
                .result
                .as_ref()
                .is_some_and(|p| !p.preserves_player_ledgers)
        {
            d = d.child(quiet(
                "当前服主套件不能确认会保留玩家余额账本。请更新后再恢复配置与模组，或只选地图。",
                cx,
            ));
        } else if let Some(p) = &self.result {
            if self.config {
                d = d.child(quiet("本次不会替换玩家余额账本。", cx));
            }
            let summary = if let Some(n) = p.by_scope {
                let mut labels = vec![];
                if self.world {
                    labels.push(if n.world == 0 {
                        "地图 0 处，本次不会恢复地图".to_string()
                    } else {
                        format!("地图 {} 处", n.world)
                    })
                }
                if self.config {
                    labels.push(if n.config == 0 {
                        "配置与模组 0 处，本次不改动配置与模组".to_string()
                    } else {
                        format!("配置与模组 {} 处", n.config)
                    })
                }
                labels.join("  ·  ")
            } else if self.world && self.config {
                format!(
                    "共 {} 处。旧套件无法分别核实地图和配置数量，请查看清单或单独勾选。",
                    p.count
                )
            } else {
                format!(
                    "{} {} 处",
                    if self.world {
                        "地图"
                    } else {
                        "配置与模组"
                    },
                    p.count
                )
            };
            let missed = p
                .by_scope
                .is_some_and(|n| self.world && n.world == 0 || self.config && n.config == 0)
                || p.count == 0
                || p.by_scope.is_none() && self.world && self.config;
            d = d.child(
                div()
                    .id("rollback-scope-counts")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(summary.clone())
                    .child(crate::ui::message(summary, missed, cx)),
            );
            if p.count > 0 {
                d = d.child(
                    crate::ui::panel(cx)
                        .p_3()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("将替换或新增 {} 处", p.count)),
                        )
                        .child(
                            div()
                                .id("rollback-targets")
                                .max_h(px(114.))
                                .overflow_y_scroll()
                                .font_family("Consolas")
                                .text_sm()
                                .children(p.targets.iter().cloned().map(|v| div().child(v))),
                        )
                        .when(p.count > p.targets.len() as u64, |d| {
                            d.child(quiet(
                                format!("另有 {} 处", p.count - p.targets.len() as u64),
                                cx,
                            ))
                        }),
                );
            }
        } else {
            d = d.child(quiet(
                if self.loading {
                    "正在读取备份清单…"
                } else {
                    "可以多选。勾选后先查看清单，不会立即改动服务器。"
                },
                cx,
            ))
        }
        let content = d.children(self.note.clone().map(|n| crate::ui::message(n, true, cx)));
        crate::ui::column().child(content).child(
            row()
                .justify_end()
                .children(
                    self.approved_plan()
                        .map(|_| quiet("替换前会留下安全备份。", cx)),
                )
                .child(div().flex_1())
                .child(
                    Button::new("cancel-rollback")
                        .outline()
                        .label("取消")
                        .disabled(self.working)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("apply-rollback")
                        .danger()
                        .label(if self.working {
                            "正在恢复…".to_owned()
                        } else if let Some(plan) = self.approved_plan() {
                            plan.action()
                        } else {
                            "确认恢复".to_owned()
                        })
                        .disabled(self.working || self.approved_plan().is_none())
                        .on_click(cx.listener(|s, _, _, cx| s.confirm(cx))),
                ),
        )
    }
}
mod bookmarks;
mod materials;
mod view;

#[cfg(test)]
mod receipt_tests;
