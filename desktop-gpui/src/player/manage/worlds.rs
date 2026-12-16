use super::*;
use crate::{
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
    settings::{muted, section, title},
    transfers::bytes,
};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{
    checkbox::Checkbox,
    input::{Input, InputState},
};
use std::{collections::BTreeSet, path::PathBuf};
use ylmcl_app::{
    export_selection::Review,
    saves::{CopyReview, Destination, Incoming, Published, World},
};
use ylmcl_contract::InstanceSummary;

struct List {
    shared: bool,
    worlds: Vec<World>,
    targets: Vec<InstanceSummary>,
    extras: Vec<String>,
}
enum Pending {
    Copy(CopyReview),
    Import(Incoming),
    Export(Review),
}
enum Done {
    List(List),
    Ready(Arc<Pending>),
    Written(Published),
    Exported(PathBuf),
    Cancelled,
}
pub(super) struct Panel {
    id: String,
    owner: WeakEntity<Desktop>,
    service: Arc<AppService>,
    files: FileWork,
    dir: PathBuf,
    worlds: Picker,
    targets: Picker,
    _subs: Vec<Subscription>,
    input: Entity<InputState>,
    folder: Option<String>,
    icon: Option<Arc<RenderImage>>,
    icon_epoch: u64,
    target: String,
    extras: BTreeSet<String>,
    list: Option<List>,
    review: Option<Arc<Pending>>,
    busy: Option<&'static str>,
    incoming: Option<PathBuf>,
    accepted: bool,
    error: Option<String>,
    result: Option<Published>,
}
fn row() -> Div {
    div().flex().gap_2().items_center().flex_wrap()
}
fn describe(i: &InstanceSummary) -> String {
    i.components
        .iter()
        .map(|c| {
            format!(
                "{} {}",
                if c.id == "game" { "Minecraft" } else { &c.id },
                c.version
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
fn info(world: &World) -> String {
    let Ok(level) = &world.level else {
        return "无法读取存档信息，可以打开目录或导出原始文件。".into();
    };
    let mut facts = Vec::new();
    if level.hardcore == Some(true) {
        facts.push("极限模式".into());
    } else if let Some(mode) = level.mode.and_then(|m| match m {
        0 => Some("生存模式"),
        1 => Some("创造模式"),
        2 => Some("冒险模式"),
        3 => Some("旁观模式"),
        _ => None,
    }) {
        facts.push(mode.into());
    }
    if let Some(name) = level
        .version
        .as_ref()
        .and_then(|v| v.name.as_deref())
        .filter(|s| !s.is_empty())
    {
        facts.push(format!("Minecraft {name}"));
    }
    if let Some(time) = level
        .last_played
        .and_then(chrono::DateTime::from_timestamp_millis)
    {
        facts.push(format!(
            "上次游玩 {}",
            time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
        ));
    }
    if facts.is_empty() {
        "存档未记录游戏版本和上次游玩时间".into()
    } else {
        facts.join("  ·  ")
    }
}

fn world_details(world: &World) -> String {
    let path = world.path.display();
    match &world.level {
        Ok(l) => l.data_version.map_or_else(
            || path.to_string(),
            |number| format!("{path}\n存档数据版本 {number}"),
        ),
        Err(e) => format!("{path}\n无法读取 level.dat。{e}"),
    }
}
impl Panel {
    pub(super) fn new(parent: &Manage, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let worlds = picker::new(w, cx);
        let targets = picker::new(w, cx);
        let id = parent.row.instance.id.clone();
        let subs = vec![
            cx.subscribe(&worlds, |s: &mut Self, _, e: &Confirm, cx| {
                if s.busy.is_none() {
                    s.folder = (!e.0.is_empty()).then(|| e.0.clone());
                    s.update_icon(cx);
                    s.clear(cx)
                }
            }),
            cx.subscribe(&targets, |s: &mut Self, _, e: &Confirm, cx| {
                if s.busy.is_none() {
                    s.target = e.0.clone();
                    s.clear(cx)
                }
            }),
        ];
        cx.on_release(|panel: &mut Panel, cx| {
            if let Some(image) = panel.icon.take() {
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        })
        .detach();
        let mut s = Self {
            id: id.clone(),
            target: id,
            service: parent.service.clone(),
            owner: parent.owner.clone(),
            files: parent.files.clone(),
            dir: parent.data.clone(),
            worlds,
            targets,
            _subs: subs,
            input: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名")),
            folder: None,
            icon: None,
            icon_epoch: 0,
            extras: BTreeSet::new(),
            list: None,
            busy: None,
            incoming: None,
            review: None,
            error: None,
            result: None,
            accepted: false,
        };
        s.load(cx);
        s
    }
    fn update_icon(&mut self, cx: &mut Context<Self>) {
        self.icon_epoch += 1;
        let epoch = self.icon_epoch;
        if let Some(old) = self.icon.take() {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let id = self.id.clone();
        let app = self.service.clone();
        let work = self.files.run(move || {
            let png = app.world_icon_png(&id, &folder)?;
            crate::catalog_art::world_preview(&png)
        });
        cx.spawn(async move |panel, cx| {
            if let Ok(Some(icon)) = work.await {
                let _ = panel.update(cx, |s, cx| {
                    if epoch == s.icon_epoch {
                        s.icon = Some(icon);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.review = None;
        self.result = None;
        self.accepted = false;
        self.error = None;
        cx.notify()
    }
    fn run(
        &mut self,
        what: &'static str,
        work: impl Future<Output = Result<Done, String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(what);
        self.error = None;
        let owner = self.owner.clone();
        cx.spawn(async move |v, cx| {
            let result = work.await;
            if matches!(result, Ok(Done::Written(_))) {
                let _ = owner.update(cx, |d, _| {
                    let _ = d.send.send(Event::RefreshShelf);
                });
            }
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Err(e) => {
                        s.incoming = None;
                        s.error = Some(e)
                    }
                    Ok(Done::List(l)) => {
                        if s.list.is_none() {
                            s.folder = l.worlds.first().map(|w| w.folder.clone());
                        } else if !l
                            .worlds
                            .iter()
                            .any(|i| Some(&i.folder) == s.folder.as_ref())
                        {
                            s.folder = None;
                        }
                        if !l.targets.iter().any(|i| i.id == s.target) {
                            s.target = s.id.clone()
                        }
                        s.extras.retain(|n| l.extras.contains(n));
                        s.list = Some(l);
                        s.update_icon(cx);
                        if let Some(path) = s.incoming.take() {
                            s.import_from(false, Some(path), cx);
                        }
                    }
                    Ok(Done::Ready(plan)) => {
                        s.accepted = false;
                        s.review = Some(plan);
                        s.result = None
                    }
                    Ok(Done::Written(r)) => {
                        s.review = None;
                        if r.instance_id == s.id && !r.created {
                            s.folder = r
                                .path
                                .file_name()
                                .and_then(|p| p.to_str())
                                .map(str::to_owned);
                        }
                        s.result = Some(r);
                        s.load(cx);
                    }
                    Ok(Done::Exported(path)) => {
                        s.review = None;
                        s.result = Some(Published {
                            instance_id: String::new(),
                            path,
                            created: false,
                        });
                    }
                    Ok(Done::Cancelled) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let svc = self.service.clone();
        let task = self.files.run(move || {
            let (worlds, shared) = svc.world_listing(&id)?;
            let extras = if shared {
                vec![]
            } else {
                svc.world_extras(&id).unwrap_or_default()
            };
            let targets = svc
                .list_instances()?
                .instances
                .into_iter()
                .filter(|i| !i.id.starts_with("trial-"))
                .collect();
            Ok::<_, ylmcl_contract::CommandError>(Done::List(List {
                shared,
                worlds,
                targets,
                extras,
            }))
        });
        self.run(
            "正在读取世界…",
            async move { task.await?.map_err(|e| e.message) },
            cx,
        )
    }
    fn name(&self, default: String, cx: &App) -> String {
        let s = self.input.read(cx).value();
        if s.trim().is_empty() {
            default
        } else {
            s.trim().to_owned()
        }
    }
    pub(super) fn receive(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.review.is_some() || self.incoming.is_some() {
            return false;
        }
        if self.busy.is_some() {
            if self.list.is_some() {
                return false;
            }
            self.incoming = Some(path);
        } else {
            self.import_from(false, Some(path), cx)
        }
        true
    }
    fn import(&mut self, folder: bool, cx: &mut Context<Self>) {
        self.import_from(folder, None, cx)
    }
    fn import_from(&mut self, folder: bool, source: Option<PathBuf>, cx: &mut Context<Self>) {
        let dialog = crate::intake::select(
            cx,
            source,
            PathPromptOptions {
                files: !folder,
                directories: folder,
                multiple: false,
                prompt: Some(
                    if folder {
                        "选择含 level.dat 的世界文件夹"
                    } else {
                        "选择单世界 ZIP"
                    }
                    .into(),
                ),
            },
        );
        let files = self.files.clone();
        let svc = self.service.clone();
        let id = self.id.clone();
        self.run(
            "正在检查导入来源…",
            async move {
                let Some(path) = dialog.await?.and_then(|p| p.into_iter().next()) else {
                    return Ok(Done::Cancelled);
                };
                files
                    .run(move || svc.review_world_import(&id, &path))
                    .await?
                    .map(|r| Done::Ready(Arc::new(Pending::Import(r))))
                    .map_err(|e| e.message)
            },
            cx,
        )
    }
    fn preview(&mut self, mode: &'static str, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        let target = self.target.clone();
        let id = self.id.clone();
        let extras = self.extras.clone();
        let svc = self.service.clone();
        let label = folder.as_deref().unwrap_or("游戏");
        let name = self.name(
            if mode == "playable" {
                format!("{} · 独立副本", label)
            } else {
                format!("{} - 副本", label)
            },
            cx,
        );
        let task = self.files.run(move || {
            if mode == "export" {
                return svc
                    .review_world_export(&id, folder.as_deref().unwrap_or_default())
                    .map(Pending::Export);
            }
            let dest = if mode == "playable" {
                Destination::Playable { name, extras }
            } else {
                Destination::World {
                    folder: name,
                    extras: if id == target {
                        BTreeSet::new()
                    } else {
                        extras
                    },
                }
            };
            svc.review_world_copy(&id, folder.as_deref(), &target, dest)
                .map(Pending::Copy)
        });
        self.run(
            "正在核对资料和世界锁…",
            async move {
                task.await?
                    .map(|p| Done::Ready(Arc::new(p)))
                    .map_err(|e| e.message)
            },
            cx,
        )
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.review.clone() else {
            return;
        };
        let svc = self.service.clone();
        let files = self.files.clone();
        let accept = self.accepted;
        let picker = matches!(&*plan, Pending::Export(_)).then(|| {
            cx.prompt_for_new_path(
                self.dir.parent().unwrap_or(&self.dir),
                Some("Minecraft-world.zip"),
            )
        });
        let name = self.name("导入的世界".into(), cx);
        self.run(
            "正在独立写入并校验，请等待完成…",
            async move {
                if let Some(dialog) = picker {
                    let Some(mut path) = dialog
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                    else {
                        return Ok(Done::Cancelled);
                    };
                    if path.extension().is_none() {
                        path.set_extension("zip");
                    }
                    return files
                        .run(move || match &*plan {
                            Pending::Export(r) => svc
                                .write_reviewed_export(r, &path, false)
                                .map(|r| Done::Exported(r.path)),
                            _ => unreachable!(),
                        })
                        .await?
                        .map_err(|e| e.message);
                }
                match &*plan {
                    Pending::Copy(_) => {
                        files
                            .run_async(async move {
                                let Pending::Copy(r) = &*plan else {
                                    unreachable!()
                                };
                                svc.apply_world_copy(r, accept).await
                            })
                            .await?
                    }
                    Pending::Import(_) => {
                        files
                            .run(move || {
                                let Pending::Import(r) = &*plan else {
                                    unreachable!()
                                };
                                svc.import_world(r, &name)
                            })
                            .await?
                    }
                    _ => unreachable!(),
                }
                .map(Done::Written)
                .map_err(|e| e.message)
            },
            cx,
        )
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let frozen = busy || self.review.is_some();
        let compact = w.viewport_size().height < px(696.);
        let edge = if compact { 60. } else { 72. };
        let mut d = ui::column()
            .gap(px(if compact { 11. } else { 16. }))
            .max_w(px(1280.));
        let mut bar=row().child(ui::section("单人世界"))
            .child(ui::explain("world-history-guide","世界与历史",
                "游戏里的世界会随游玩不断改变。历史库保存你选择的时刻。",
                "退出游戏后可以保存世界。恢复会写到新位置，不会覆盖已有的存档。第三方备份可在「外部来源」单独浏览。",cx))
            .child(div().flex_1()).child(
            Button::new("open-world-history")
                .outline().icon(ui::icon(assets::IconName::ArchiveRestore))
                .tooltip("查看历史、保存当前世界或从已有备份取回文件")
                .label("世界历史")
                .disabled(frozen)
                .on_click(cx.listener(|s, _, w, cx| {
                    let target = s
                        .list
                        .as_ref()
                        .and_then(|l| l.targets.iter().find(|i| i.id == s.target))
                        .cloned();
                    crate::player::history::open(
                        s.service.clone(),
                        s.files.clone(),
                        s.owner.clone(),
                        Some((s.id.clone(), s.folder.clone(), target)),
                        w,
                        cx,
                    );
                })),
        );
        for (id, label, folder) in [
            ("import-world-folder", "导入目录…", true),
            ("import-world-zip", "导入 ZIP…", false),
        ] {
            bar = bar.child(
                Button::new(id)
                    .outline()
                    .label(label)
                    .disabled(frozen || self.list.as_ref().is_some_and(|l| l.shared))
                    .on_click(cx.listener(move |s, _, _, cx| s.import(folder, cx))),
            );
        }
        d = d.child(
            bar.child(
                Button::new("refresh-worlds")
                    .ghost()
                    .label("刷新")
                    .disabled(frozen)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.clear(cx);
                        s.load(cx)
                    })),
            ),
        );
        if let Some(msg) = self.busy {
            d = d.child(muted(msg, cx).id("world-busy").role(Role::Status))
        }
        if let Some(e) = &self.error {
            d = d.child(
                div()
                    .id("world-error")
                    .role(Role::Alert)
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            )
        }
        if let Some(result) = &self.result {
            let path = result.path.clone();
            let id = result.instance_id.clone();
            let label = if result.created {
                "普通实例已创建，可从游戏库继续使用"
            } else if id.is_empty() {
                "世界已导出"
            } else {
                "世界已独立写入"
            };
            let mut done = row().child(title(label)).child(
                Button::new("locate-world-result")
                    .outline()
                    .label("定位结果")
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
            let mut identity = None;
            if result.created
                && let Some(copy) = self
                    .list
                    .as_ref()
                    .and_then(|l| l.targets.iter().find(|i| i.id == id))
            {
                let offline = &copy.identity.name;
                let accounts = self
                    .owner
                    .upgrade()
                    .and_then(|d| d.read(cx).shelf.as_ref()?.accounts.as_ref().ok());
                let selected = accounts.and_then(|a| {
                    a.accounts
                        .iter()
                        .find(|ac| Some(&ac.account_id) == a.selected_account_id.as_ref())
                });
                identity = Some(match (accounts, selected) {
                    (_, Some(ac)) => format!(
                        "副本离线身份：{offline} · 当前账号：{}（{}）",
                        ac.player_name,
                        crate::accounts::kind(&ac.account_id)
                    ),
                    (Some(a), None) if a.selected_account_id.is_none() => {
                        format!("本次使用副本离线身份：{offline}")
                    }
                    _ => "无法确认当前账号，请刷新账号状态。".into(),
                });
                if selected.is_some() {
                    let copy_id = id.clone();
                    done = done.child(
                        Button::new("launch-copy-offline")
                            .outline()
                            .label("仅本次用副本离线身份")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let started = s
                                    .owner
                                    .update(cx, |d, cx| {
                                        let ok = d
                                            .dispatch_prepared_launch(
                                                copy_id.clone(),
                                                cx.global::<crate::preferences::Preferences>()
                                                    .launch_window,
                                                None,
                                                None,
                                                w,
                                            )
                                            .is_some();
                                        cx.notify();
                                        ok
                                    })
                                    .unwrap_or(false);
                                if !started {
                                    s.error = Some("启动未受理，请检查已有任务。".into());
                                    cx.notify()
                                }
                            })),
                    );
                }
            }
            if !id.is_empty() && (result.created || id != self.id) {
                done = done.child(
                    Button::new("launch-new-copy")
                        .primary()
                        .label(if result.created {
                            "按当前设置启动副本"
                        } else {
                            "启动目标实例"
                        })
                        .disabled(busy || result.created && identity.is_none())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let started = s
                                .owner
                                .update(cx, |desktop, cx| {
                                    let ok = desktop
                                        .dispatch_launch(
                                            id.clone(),
                                            cx.global::<crate::preferences::Preferences>()
                                                .launch_window,
                                            w,
                                        )
                                        .is_some();
                                    cx.notify();
                                    ok
                                })
                                .unwrap_or(false);
                            if !started {
                                s.error = Some("启动未受理，请检查账号和已有任务。".into())
                            }
                            cx.notify()
                        })),
                );
            }
            d = d.child(
                section(cx)
                    .children(identity.map(|text| muted(text, cx)))
                    .child(done)
                    .child(muted(result.path.display().to_string(), cx)),
            );
        }
        let Some(list) = &self.list else { return d };
        let target = list.targets.iter().find(|i| i.id == self.target);
        let which = target
            .map(|i| {
                let duplicate = list
                    .targets
                    .iter()
                    .filter(|v| v.name == i.name)
                    .take(2)
                    .count()
                    > 1;
                if duplicate {
                    format!("{} · {} · {}", i.name, describe(i), i.game_dir.display())
                } else {
                    format!("{} · {}", i.name, describe(i))
                }
            })
            .unwrap_or_else(|| "所选游戏已不在列表中，请重新选择".to_owned());
        if let Some(plan) = &self.review {
            let label = match &**plan {
                Pending::Import(_) => "导入世界副本",
                Pending::Export(_) => "导出一份世界存档",
                Pending::Copy(r) => match r.destination() {
                    Destination::World { .. } => "复制到已有游戏",
                    Destination::Playable { .. } => "创建独立游戏副本",
                },
            };
            let mut p = ui::panel(cx).child(ui::section(label));
            let current_game = list.targets.iter().find(|item| item.id == self.id);
            if !matches!(&**plan, Pending::Import(_))
                && let Some(item) = current_game
            {
                p = p.child(ui::note(
                    format!("当前游戏　{} · {}", item.name, item.game_dir.display()),
                    cx,
                ));
            }
            let mut require = false;
            let action = match &**plan {
                Pending::Import(r) => {
                    require = true;
                    let version = r
                        .level()
                        .version
                        .as_ref()
                        .and_then(|v| v.name.as_deref())
                        .filter(|v| !v.is_empty())
                        .map(|v| format!("Minecraft {v}"))
                        .unwrap_or_else(|| "未记录游戏版本".into());
                    let target = current_game
                        .map(|i| {
                            let mut desc = crate::player::subtitle(i);
                            if list
                                .targets
                                .iter()
                                .filter(|j| j.name == i.name)
                                .take(2)
                                .count()
                                > 1
                            {
                                desc.push_str(&format!(" · {}", i.game_dir.display()));
                            }
                            (i.name.clone(), desc)
                        })
                        .unwrap_or_else(|| ("当前游戏".to_owned(), self.dir.display().to_string()));
                    let from = if r.level().name.trim().is_empty() {
                        "未命名世界"
                    } else {
                        r.level().name.as_str()
                    };
                    let location = self.dir.display().to_string();
                    p=p.child(ui::row().gap_3().bg(cx.theme().secondary).rounded(px(10.)).p_3()
                        .child(ui::column().gap_1().min_w_0().flex_1()
                             .child(ui::section(from.to_owned()).truncate())
                             .child(ui::note(format!("{version} · {} 个文件 · {}",r.files(),bytes(r.bytes())),cx)))
                        .child(ui::icon(assets::IconName::ArrowRight).text_color(cx.theme().primary))
                        .child(ui::column().min_w_0().flex_1().gap_1()
                            .child(div().id("world-import-target").test_support().role(Role::Status)
                                .aria_label(target.0.clone()).child(ui::section(target.0).truncate())
                                .tooltip(move|w,cx|component::tooltip::Tooltip::new(location.clone()).build(w,cx)))
                            .child(ui::note(target.1,cx))))
                      .child(ui::note("新增一份存档，保留原世界和已有存档。只导入可信来源的世界，随附的数据包可能改变玩法。",cx))
                      .child(ui::row().gap_3().child("存档文件夹名").child(ui::note("留空使用「导入的世界」",cx)))
                      .child(Input::new(&self.input).id("incoming-world-name").aria_label("存档文件夹名").disabled(busy));
                    "导入副本"
                }
                Pending::Export(r) => {
                    p = p.child(muted(
                        format!(
                            "{} · 独立 ZIP · {} 项 · 约 {}。包含玩家数据，仅限私人迁移。",
                            self.folder.as_deref().unwrap_or_default(),
                            r.entries(),
                            bytes(r.bytes())
                        ),
                        cx,
                    ));
                    "保存世界 ZIP…"
                }
                Pending::Copy(r) => {
                    require = r.cross_instance();
                    let selected = self
                        .folder
                        .as_ref()
                        .and_then(|folder| list.worlds.iter().find(|i| &i.folder == folder));
                    let from = selected
                        .map(|i| {
                            i.level
                                .as_ref()
                                .map_or_else(|_| i.folder.clone(), |l| l.name.clone())
                        })
                        .unwrap_or_else(|| "不带世界".to_owned());
                    p = p
                        .child(
                            ui::row()
                                .gap_3()
                                .when_some(self.icon.as_ref(), |d, icon| {
                                    d.child(img(icon.clone()).size(px(52.)).rounded(px(9.)))
                                })
                                .child(
                                    ui::column()
                                        .flex_1()
                                        .gap_1()
                                        .child(
                                            ui::row().child(ui::section(from).truncate()).children(
                                                self.folder.as_ref().map(|name| {
                                                    ui::tag(name.clone(), cx.theme().primary)
                                                }),
                                            ),
                                        )
                                        .child(ui::note(
                                            format!(
                                                "世界与附带资料 · {} 个文件 · {}",
                                                r.files(),
                                                bytes(r.bytes())
                                            ),
                                            cx,
                                        )),
                                ),
                        )
                        .child(
                            ui::row()
                                .child(
                                    ui::icon(assets::IconName::ArrowRight)
                                        .text_color(cx.theme().primary),
                                )
                                .child(ui::note(format!("目标游戏　{which}"), cx)),
                        );
                    match r.destination() {
                        Destination::World { folder, extras } => {
                            p = p
                                .child(format!("将新增存档文件夹「{folder}」，不会覆盖已有世界。"));
                            if !extras.is_empty() {
                                p = p.child(format!(
                                    "同时新增资料：{}",
                                    extras.iter().cloned().collect::<Vec<_>>().join("、")
                                ));
                            }
                            "确认复制世界"
                        }
                        Destination::Playable { name, extras } => {
                            let detail = "副本包含目标版本、依赖库、资源、模组、配置、脚本、资源包和光影。沿用来源离线身份，启动时也可使用当前账号。其他世界、账号、启动命令和自定义参数不会复制。缺少的依赖仍需补齐。";
                            let included = if extras.is_empty() {
                                "无".into()
                            } else {
                                extras.iter().cloned().collect::<Vec<_>>().join("、")
                            };
                            p = p
                                .child(format!("新游戏名称　{name}"))
                                .child(muted(detail, cx))
                                .child(muted(format!("从来源附带：{included}"), cx));
                            "确认创建长期副本"
                        }
                    }
                }
            };
            if require {
                p=p.child(Checkbox::new("accept-world-version").label("我已核对目标游戏。即使版本和加载器相同，也可能丢失方块、物品或模组数据。").checked(self.accepted).disabled(busy).on_click(cx.listener(|s,on,_,cx|{s.accepted = *on;cx.notify()})))
            }
            return d.child(
                p.child(
                    row()
                        .child(
                            Button::new("commit-world")
                                .primary()
                                .label(action)
                                .disabled(busy || require && !self.accepted)
                                .on_click(cx.listener(|s, _, _, cx| s.apply(cx))),
                        )
                        .child(
                            Button::new("cancel-world")
                                .ghost()
                                .label("取消")
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| s.clear(cx))),
                        ),
                ),
            );
        }
        let current = list
            .worlds
            .iter()
            .find(|i| Some(&i.folder) == self.folder.as_ref());
        let mut choices = vec![Choice::new("", "不带世界", "只复制实例运行环境")];
        choices.extend(list.worlds.iter().map(|i| {
            Choice::new(
                &i.folder,
                i.level.as_ref().map_or_else(
                    |_| i.folder.clone(),
                    |l| {
                        if l.name == i.folder {
                            l.name.clone()
                        } else {
                            format!("{}  ·  {}", l.name, i.folder)
                        }
                    },
                ),
                info(i),
            )
        }));
        picker::sync(
            &self.worlds,
            choices,
            Some(self.folder.as_ref().unwrap_or(&String::new())),
            w,
            cx,
        );
        let mut card = ui::panel(cx)
            .gap_3()
            .p_4()
            .when(compact, |d| d.py_2().gap_2())
            .child(
                ui::row()
                    .w_full()
                    .child(ui::section("选择世界"))
                    .child(ui::note(format!("共 {} 个", list.worlds.len()), cx))
                    .child(div().flex_1())
                    .child(
                        div().w(relative(0.50)).min_w_0().child(
                            Field::new(&self.worlds)
                                .accessibility_label("选择世界")
                                .disabled(busy),
                        ),
                    ),
            );
        if let Some(i) = current {
            let path = i.path.join("level.dat");
            let label = i
                .level
                .as_ref()
                .map_or_else(|_| i.folder.clone(), |l| l.name.clone());
            let art = if let Some(icon) = &self.icon {
                div()
                    .id("selected-world-icon")
                    .test_support()
                    .role(Role::Group)
                    .aria_label("当前存档图标")
                    .child(
                        img(icon.clone())
                            .rounded(px(10.))
                            .size(px(edge))
                            .object_fit(ObjectFit::Contain),
                    )
            } else {
                div().id("selected-world-art").test_support().child(
                    img(crate::art::landmark(&i.folder))
                        .size(px(edge))
                        .object_fit(ObjectFit::Contain),
                )
            };
            card = card.child(
                ui::row()
                    .gap_4()
                    .py_1()
                    .child(art.flex_shrink_0())
                    .child(
                        ui::column()
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .child(
                                ui::row()
                                    .w_full()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(21.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(label),
                                    )
                                    .child(ui::tag(i.folder.clone(), cx.theme().primary)),
                            )
                            .child(ui::note(info(i), cx)),
                    )
                    .child(
                        Button::new("world-folder")
                            .ghost()
                            .icon(ui::icon(assets::IconName::FolderOpen))
                            .accessibility_label("打开世界目录")
                            .tooltip(format!("打开世界目录\n{}", world_details(i)))
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                    .child(
                        Button::new("export-world")
                            .outline()
                            .label("导出世界…")
                            .disabled(busy || list.shared)
                            .on_click(cx.listener(|s, _, _, cx| s.preview("export", cx))),
                    ),
            );
        } else if list.worlds.is_empty() && !list.shared {
            card = ui::panel(cx).child(ui::row().gap_4()
                .child(img(crate::art::landmark(&self.id)).size(px(78.)).object_fit(ObjectFit::Contain))
                .child(ui::column().gap_1().child(ui::section("还没有单人世界"))
                    .child(ui::note("在游戏里创建世界后，回来就能在这里找到它。也可以从目录或 ZIP 导入。",cx))));
        }
        if list.shared {
            return d.child(card.child(muted("多个版本共用这个游戏目录。这里可以查看和定位世界，不能按单个版本导入、导出、复制或收录。退出所有使用该目录的游戏后，可打开世界目录，另存整个文件夹。",cx)));
        }
        d = d.child(card);
        picker::sync(
            &self.targets,
            list.targets
                .iter()
                .map(|i| {
                    Choice::new(
                        &i.id,
                        format!(
                            "{}{}",
                            i.name,
                            if i.id == self.id { "（当前）" } else { "" }
                        ),
                        format!("{} · {}", describe(i), i.game_dir.display()),
                    )
                })
                .collect(),
            Some(&self.target),
            w,
            cx,
        );
        let mut copy=ui::panel(cx).p_4().when(compact,|d|d.py_2().gap_2()).child(ui::row()
            .child(ui::section("复制世界与游戏"))
            .child(ui::explain("copy-guide","长期副本",
                "想试新版又怕影响原世界？可以用另一个版本建立副本，带上选中的世界。",
                "仅复制世界会向已有游戏添加存档。新建长期副本会创建独立游戏，保留原件。两个操作都可以先预览。",cx)))
            .child(ui::row().gap_4()
                .child(ui::column().flex_1().gap_1().child(ui::note("目标游戏",cx))
                    .child(Field::new(&self.targets).accessibility_label("选择候选实例").disabled(busy)))
                .child(ui::column().flex_1().gap_1().child(ui::note("副本名称",cx))
                    .child(Input::new(&self.input).id("world-copy-name").aria_label("副本名称").disabled(busy))))
            .child(ui::note(if current.is_some(){format!("将使用 {which}。仅复制世界时，存档会放进这份游戏。")}
                else{"未选择世界。只复制目标游戏的运行环境和明确勾选的资料。".into()},cx));
        if !list.extras.is_empty() {
            let mut extras = row();
            for (idx, name) in list.extras.iter().enumerate() {
                let n = name.clone();
                extras = extras.child(
                    Checkbox::new(("world-extra", idx))
                        .label(name.clone())
                        .checked(self.extras.contains(name))
                        .disabled(busy)
                        .on_click(cx.listener(move |s, on, _, cx| {
                            if *on {
                                s.extras.insert(n.clone());
                            } else {
                                s.extras.remove(&n);
                            }
                            s.clear(cx)
                        })),
                );
            }
            copy = copy
                .child(muted(
                    if self.target == self.id {
                        "仅新建长期副本时附带原实例资料（所选目录整体复制）"
                    } else {
                        "从原实例附带以下资料（整个目录）。复制到已有实例时同名资料会阻止提交。"
                    },
                    cx,
                ))
                .child(extras);
        }
        let valid = current.is_none_or(|i| i.level.is_ok());
        let installed = target.is_some_and(|i| i.installed);
        if !installed {
            copy = copy.child(muted("先安装目标游戏，即可创建可游玩的副本。", cx));
        }
        d.child(
            copy.child(
                row()
                    .child(
                        Button::new("preview-world-only")
                            .outline()
                            .label(if self.target != self.id && !self.extras.is_empty() {
                                "复制世界和资料…"
                            } else {
                                "仅复制世界…"
                            })
                            .tooltip("只向目标游戏添加新存档，不替换已有世界")
                            .disabled(busy || current.is_none() || !valid || target.is_none())
                            .on_click(cx.listener(|s, _, _, cx| s.preview("world", cx))),
                    )
                    .child(
                        Button::new("preview-playable")
                            .primary()
                            .label("新建长期副本…")
                            .tooltip("先查看要复制的游戏文件、存档和范围，再决定是否创建")
                            .disabled(busy || !installed || !valid)
                            .on_click(cx.listener(|s, _, _, cx| s.preview("playable", cx))),
                    ),
            ),
        )
    }
}
