use super::*;
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::component::WindowExt;
mod environment;
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    #[serde(rename = "type")]
    family: String,
    name: String,
    file: String,
    version: Option<Value>,
    description: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    depends: Vec<String>,
    #[serde(default)]
    commands: Vec<String>,
    #[serde(default)]
    mod_ids: Vec<String>,
    #[serde(default)]
    client_only: bool,
    enabled_on_disk: bool,
    error: Option<String>,
}
impl Item {
    fn key(&self) -> String {
        format!(
            "{}{}",
            if self.family == "mod" { "mods/" } else { "" },
            self.file.strip_suffix(".disabled").unwrap_or(&self.file)
        )
    }
    fn state(&self) -> &str {
        if self.error.is_some() {
            "需核对"
        } else if self.client_only {
            "仅客户端"
        } else if self.enabled_on_disk {
            "未停用"
        } else {
            "已停用"
        }
    }
}
#[derive(Deserialize)]
struct Inventory {
    kind: String,
    version: Option<String>,
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct Change {
    target: String,
    name: String,
    kind: String,
}
#[derive(Deserialize)]
struct Pending {
    revision: String,
    changes: Vec<Change>,
}
struct Snapshot {
    inv: Inventory,
    plan: Pending,
}
const FILTERS: [&str; 7] = [
    "全部",
    "未停用",
    "已停用",
    "有计划",
    "需核对",
    "仅客户端",
    "重复文件",
];
pub(in crate::server) struct Extensions {
    b: Binding,
    owner: WeakEntity<Workspace>,
    q: Entity<InputState>,
    filter: Picker,
    kind: String,
    selected: Option<String>,
    snap: Option<Snapshot>,
    busy: bool,
    writing: bool,
    seq: u64,
    notice: Option<Result<String, String>>,
    environment: Option<Entity<environment::Tools>>,
    show_environment: bool,
    drop_jar: Option<PathBuf>,
    _subs: Vec<Subscription>,
}
impl Extensions {
    pub(super) fn new(
        b: Binding,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let q = cx.new(|cx| InputState::new(w, cx).placeholder("名称、文件或 /命令"));
        let filter = picker::new(w, cx);
        let kind = "全部".to_string();
        picker::sync(
            &filter,
            FILTERS.into_iter().map(|k| Choice::new(k, k, "")).collect(),
            Some(&kind),
            w,
            cx,
        );
        let subs = vec![
            cx.subscribe(&q, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&filter, |s, _, Confirm(k): &Confirm, cx| {
                s.kind = k.clone();
                cx.notify()
            }),
        ];
        Self {
            b,
            owner,
            q,
            filter,
            kind,
            selected: None,
            snap: None,
            busy: false,
            writing: false,
            seq: 0,
            notice: None,
            environment: None,
            show_environment: false,
            drop_jar: None,
            _subs: subs,
        }
    }
    pub(in crate::server) fn target(&mut self, file: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.show_environment = false;
        self.q
            .update(cx, |i, cx| i.set_value(file.to_owned(), w, cx));
        self.kind = "全部".into();
        picker::sync(
            &self.filter,
            FILTERS.into_iter().map(|k| Choice::new(k, k, "")).collect(),
            Some(&self.kind),
            w,
            cx,
        );
        self.selected = Some(format!("plugin:{file}"));
    }
    pub(in crate::server) fn load(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.seq += 1;
        let seq = self.seq;
        self.busy = true;
        let b = self.b.clone();
        let rt = b.rt.clone();
        let t = rt.spawn_blocking(move || {
            Ok::<_, String>(Snapshot {
                inv: b.call("extensionInventory", json!({}))?,
                plan: b.call("pending", json!({}))?,
            })
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.seq != seq {
                    return;
                }
                s.busy = false;
                match r {
                    Ok(snap) => s.snap = Some(snap),
                    Err(e) => {
                        s.snap = None;
                        s.notice = Some(Err(e))
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn mutate(&mut self, op: &'static str, args: Value, msg: String, cx: &mut Context<Self>) {
        if self.writing || self.busy {
            return;
        }
        self.writing = true;
        self.notice = None;
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>(op, args).await;
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                s.notice = Some(r.map(|_| msg));
                s.load(cx)
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn dropped(&mut self, id: &str, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.b.id != id || self.writing {
            return false;
        }
        self.show_environment = false;
        self.drop_jar = Some(path);
        cx.notify();
        true
    }

    fn stage_local(&mut self, p: &std::path::Path, cx: &mut Context<Self>) {
        self.mutate(
            "stageLocalExtension",
            json!({"jar":p}),
            "扩展已加入维护草稿，尚未装入运行中的服务器。".into(),
            cx,
        )
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.busy {
            return;
        }
        self.writing = true;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择本地扩展 JAR".into()),
        });
        cx.spawn(async move |v, cx| {
            let r = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                match r {
                    Ok(Some(ps)) => {
                        if let Some(p) = ps.first() {
                            s.stage_local(p, cx)
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn toggle(&mut self, item: &Item, w: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = &self.snap else { return };
        let key = item.key();
        let revision = snap.plan.revision.clone();
        let enable = !item.enabled_on_disk;
        let others = snap
            .inv
            .items
            .iter()
            .filter(|other| {
                other.key() != key
                    && other.enabled_on_disk
                    && !snap.plan.changes.iter().any(|p| {
                        p.target.eq_ignore_ascii_case(&other.key())
                            && matches!(p.kind.as_str(), "disable" | "modDisable")
                    })
                    && other.depends.iter().any(|dep| {
                        item.mod_ids
                            .iter()
                            .chain(std::iter::once(&item.name))
                            .any(|n| n.eq_ignore_ascii_case(dep))
                    })
            })
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>();
        let args = json!({"target":key,"enable":enable,"revision":revision});
        let msg = format!(
            "{} 已计划{}，文件仍保持原状。",
            item.name,
            if enable { "启用" } else { "停用" }
        );
        if !enable && !others.is_empty() {
            let note = format!(
                "{} 声明依赖 {}。这一步只加入维护草稿；请一起检查依赖。",
                others.join("、"),
                item.name
            );
            let owner = cx.weak_entity();
            w.open_dialog(cx, move |d, _, _| {
                let o = owner.clone();
                let args = args.clone();
                let msg = msg.clone();
                d.centered()
                    .title("核对受影响的扩展")
                    .child(note.clone())
                    .child(
                        row()
                            .justify_end()
                            .child(
                                Button::new("cancel-disable")
                                    .ghost()
                                    .label("取消")
                                    .on_click(|_, w, cx| w.close_dialog(cx)),
                            )
                            .child(
                                Button::new("plan-disable")
                                    .primary()
                                    .label("仍然计划停用")
                                    .on_click(move |_, w, cx| {
                                        w.close_dialog(cx);
                                        let _ = o.update(cx, |s, cx| {
                                            s.mutate(
                                                "toggleExtension",
                                                args.clone(),
                                                msg.clone(),
                                                cx,
                                            )
                                        });
                                    }),
                            ),
                    )
            })
        } else {
            self.mutate("toggleExtension", args, msg, cx)
        }
    }
}
impl Render for Extensions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.show_environment {
            return group(cx)
                .child(
                    row()
                        .justify_between()
                        .child(title("环境对照与副本排查"))
                        .child(
                            Button::new("leave-server-environment")
                                .ghost()
                                .label("返回扩展库存")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.show_environment = false;
                                    cx.notify();
                                })),
                        ),
                )
                .children(self.environment.clone());
        }
        let locked = self.writing || self.busy;
        let mut d = group(cx)
            .child(
                row()
                    .justify_between()
                    .child(title("模组与插件"))
                    .child(
                        row()
                            .child(
                                Button::new("open-server-environment")
                                    .outline()
                                    .label("环境对照与排查…")
                                    .tooltip("对比游戏与服务端环境，查看差异后再决定是否用副本排查。")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let b = s.b.clone();
                                        s.environment.get_or_insert_with(|| {
                                            cx.new(|cx| environment::Tools::new(b, w, cx))
                                        });
                                        s.show_environment = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("refresh-extensions")
                                    .ghost()
                                    .label("刷新")
                                    .disabled(locked)
                                    .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                            )
                            .child(
                                Button::new("local-extension")
                                    .outline()
                                    .label("从本地 JAR 加入草稿")
                                    .tooltip("选择可信的本地模组或插件。先加入这台服的维护草稿，尚不会加载。")
                                    .disabled(locked)
                                    .on_click(cx.listener(|s, _, _, cx| s.pick(cx))),
                            ),
                    ),
            )
            .children(self.drop_jar.as_ref().map(|p|{
                let path=p.clone();
                crate::ui::panel(cx).gap_2()
                .child(div().truncate().child(p.file_name().unwrap_or_default().to_string_lossy().into_owned()))
                .child(crate::ui::note(format!("目标为 {}。只加入维护草稿，应用前不会加载。请核实 JAR 来源。",self.b.caption),cx))
                .child(row()
                   .child(Button::new("drop-extension-add").primary().label("加入维护草稿").disabled(locked||self.snap.is_none())
                      .on_click(cx.listener(move |s,_,_,cx|{
                        if !s.writing&&!s.busy&&s.snap.is_some()&&s.drop_jar.as_ref()==Some(&path){
                            s.drop_jar=None;
                            s.stage_local(&path,cx);
                        }
                      })))
                   .child(Button::new("drop-extension-cancel").ghost().label("取消").on_click(cx.listener(|s,_,_,cx|{s.drop_jar=None;cx.notify()}))))
            }))
            .child(message(&self.notice, cx));
        let Some(snap) = &self.snap else {
            return d.when(self.busy, |d| d.child("正在读取服务器扩展…"));
        };
        let query = self.q.read(cx).value().trim().to_lowercase();
        d = d
            .child(quiet(
                format!(
                    "{} {} · 磁盘中 {} 项。JAR 会在应用后随服务器运行，请核对来源。",
                    snap.inv.kind,
                    snap.inv.version.as_deref().unwrap_or(""),
                    snap.inv.items.len()
                ),
                cx,
            ))
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.q).aria_label("查找模组或插件")),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .h(px(35.))
                            .child(Field::new(&self.filter).accessibility_label("扩展状态")),
                    )
                    .child(
                        Button::new("ext-plan")
                            .ghost()
                            .label("待执行改动")
                            .on_click(cx.listener(|s, _, _, cx| route(&s.owner, Tab::Changes, cx))),
                    ),
            );
        let mut n = 0;
        let mut counts = std::collections::HashMap::new();
        for item in &snap.inv.items {
            *counts.entry(item.key().to_lowercase()).or_insert(0usize) += 1;
        }
        for (i, item) in snap.inv.items.iter().enumerate() {
            let key = item.key();
            let pending = snap
                .plan
                .changes
                .iter()
                .find(|p| p.target.eq_ignore_ascii_case(&key));
            let duplicate = counts[&key.to_lowercase()] > 1;
            let label = item.state();
            if !(match self.kind.as_str() {
                "全部" => true,
                "有计划" => pending.is_some(),
                "重复文件" => duplicate,
                "需核对" => duplicate || item.error.is_some(),
                k => k == label,
            }) {
                continue;
            }
            if let Some(cmd) = query.strip_prefix('/') {
                if !item.commands.iter().any(|c| c.to_lowercase().contains(cmd)) {
                    continue;
                }
            } else if !query.is_empty()
                && !format!(
                    "{} {} {} {}",
                    item.name,
                    item.file,
                    item.mod_ids.join(" "),
                    item.description.as_deref().unwrap_or("")
                )
                .to_lowercase()
                .contains(&query)
            {
                continue;
            }
            n += 1;
            let view_key = format!("{}:{}", item.family, item.file);
            let open = self.selected.as_ref() == Some(&view_key);
            let name = item.name.clone();
            let toggle = item.clone();
            let mut line = row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            Button::new(("ext-item", i))
                                .ghost()
                                .accessibility_label(format!("查看{}详情", item.name))
                                .justify_start()
                                .label(item.name.clone())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.selected = if s.selected.as_ref() == Some(&view_key) {
                                        None
                                    } else {
                                        Some(view_key.clone())
                                    };
                                    cx.notify()
                                })),
                        )
                        .child(quiet(
                            format!(
                                "{} · {} · {}",
                                if item.family == "mod" {
                                    "模组"
                                } else {
                                    "插件"
                                },
                                label,
                                item.file
                            ),
                            cx,
                        )),
                )
                .children(
                    pending.map(|p| quiet(super::maintenance::change_kind(&p.kind).to_owned(), cx)),
                );
            if let Some(p) = pending {
                let rev = snap.plan.revision.clone();
                let target = p.target.clone();
                line = line.child(
                    Button::new(("undo-ext", i))
                        .outline()
                        .label("撤回计划")
                        .disabled(locked)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.mutate(
                                "discard",
                                json!({"target":target,"revision":rev}),
                                "已撤回计划。".into(),
                                cx,
                            )
                        })),
                )
            } else {
                line = line.child(
                    Button::new(("toggle-ext", i))
                        .outline()
                        .accessibility_label(format!(
                            "计划{} {name}",
                            if item.enabled_on_disk {
                                "停用"
                            } else {
                                "启用"
                            }
                        ))
                        .label(if item.enabled_on_disk {
                            "计划停用"
                        } else {
                            "计划启用"
                        })
                        .disabled(
                            locked
                                || duplicate
                                || item.error.is_some()
                                || (!item.enabled_on_disk && item.client_only),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.toggle(&toggle, w, cx))),
                )
            }
            d = d.child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .py_2()
                    .child(line),
            );
            if open {
                if item.family == "plugin" {
                    let key = item.file.clone();
                    d = d.child(
                        row().child(
                            Button::new(("plugin-handoff", i))
                                .ghost()
                                .label("交班时跟进这个插件")
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.b.handoff(json!({"kind":"plugin","id":key}), w, cx)
                                })),
                        ),
                    );
                }

                d = d.children(item.description.clone()).children(
                    item.error
                        .clone()
                        .map(|e| div().text_color(cx.theme().danger).child(e)),
                );
                for (k, value) in [
                    (
                        "版本",
                        item.version
                            .as_ref()
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string())
                            })
                            .unwrap_or_default(),
                    ),
                    ("作者", item.authors.join("、")),
                    ("依赖", item.depends.join("、")),
                    ("命令", item.commands.join("、")),
                    ("模组编号", item.mod_ids.join("、")),
                ] {
                    if !value.is_empty() {
                        d = d.child(quiet(format!("{k}　{value}"), cx))
                    }
                }
            }
        }
        for c in &snap.plan.changes {
            if matches!(self.kind.as_str(), "全部" | "有计划")
                && !counts.contains_key(&c.target.to_lowercase())
                && matches!(c.kind.as_str(), "modInstall" | "install")
                && (query.is_empty()
                    || format!("{} {}", c.name, c.target)
                        .to_lowercase()
                        .contains(&query))
            {
                n += 1;
                d = d.child(quiet(format!("{} · 待安装 · {}", c.name, c.target), cx))
            }
        }
        if n == 0 && query.is_empty() && self.kind == "全部" {
            d=d.child(crate::ui::panel(cx)
                .child(title("这台服务器还没有扩展"))
                .child(quiet("从下载中心选择适配的扩展，或用上方按钮加入本地 JAR。正式应用前可以在待执行改动中核对。",cx))
                .child(row().child(Button::new("browse-extensions").outline().label("去下载中心")
                    .on_click(cx.listener(|s,_,_,cx|route(&s.owner,Tab::Downloads,cx))))));
        } else if n == 0 {
            d = d.child(quiet(
                "当前筛选没有结果。可以缩短关键词或切换扩展状态。",
                cx,
            ));
        }
        d
    }
}
