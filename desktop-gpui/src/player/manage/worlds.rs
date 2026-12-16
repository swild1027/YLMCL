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
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};
use ylmcl_app::{
    export_selection::Review,
    saves::{CopyReview, Destination, Incoming, Published, World},
};
use ylmcl_contract::InstanceSummary;

struct List {
    shared: bool,
    worlds: Vec<World>,
    targets: Vec<InstanceSummary>,
    numbers: HashMap<String, usize>,
    extras: Vec<String>,
}

impl List {
    fn label(&self, game: &InstanceSummary) -> String {
        crate::player::display_name(&game.name, self.numbers.get(&game.id).copied())
    }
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
    folder_name: Entity<InputState>,
    game_name: Entity<InputState>,
    incoming_name: Entity<InputState>,
    playable: bool,
    folder: Option<String>,
    icon: Option<Arc<RenderImage>>,
    icon_epoch: u64,
    target: String,
    extras: BTreeSet<String>,
    list: Option<List>,
    review: Option<Arc<Pending>>,
    show_locations: bool,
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
                    let next = (!e.0.is_empty()).then(|| e.0.clone());
                    if s.folder != next {
                        s.extras.clear();
                        s.folder = next;
                    }
                    s.update_icon(cx);
                    s.clear(cx)
                }
            }),
            cx.subscribe(&targets, |s: &mut Self, _, e: &Confirm, cx| {
                if s.busy.is_none() {
                    if s.target != e.0 {
                        s.target = e.0.clone();
                        s.extras.clear();
                    }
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
            folder_name: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名")),
            game_name: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名")),
            incoming_name: cx.new(|cx| InputState::new(w, cx).placeholder("导入的世界")),
            playable: false,
            folder: None,
            icon: None,
            icon_epoch: 0,
            extras: BTreeSet::new(),
            list: None,
            busy: None,
            incoming: None,
            review: None,
            show_locations: false,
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
                        }
                        // Keep missing choices unmatched. Never turn a vanished world
                        // into an environment-only copy or silently retarget a write.
                        s.extras.retain(|n| l.extras.contains(n));
                        s.list = Some(l);
                        s.update_icon(cx);
                        if let Some(path) = s.incoming.take() {
                            s.import_from(false, Some(path), cx);
                        }
                    }
                    Ok(Done::Ready(plan)) => {
                        s.accepted = false;
                        s.show_locations = s.list.as_ref().is_some_and(|list| match &*plan {
                            Pending::Copy(r) => {
                                list.numbers.contains_key(&r.target().id)
                                    || list.numbers.contains_key(&r.source().id)
                            }
                            Pending::Import(r) => list.numbers.contains_key(&r.target().id),
                            Pending::Export(_) => list.numbers.contains_key(&s.id),
                        });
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
            let games = svc.list_instances()?.instances;
            let numbers = games
                .iter()
                .zip(crate::player::namesakes(
                    games.iter().map(|i| (i.name.as_str(), i.id.as_str())),
                ))
                .filter_map(|(game, n)| n.map(|n| (game.id.clone(), n)))
                .collect();
            let targets = games
                .into_iter()
                .filter(|i| !i.id.starts_with("trial-"))
                .collect();
            Ok::<_, ylmcl_contract::CommandError>(Done::List(List {
                shared,
                worlds,
                targets,
                numbers,
                extras,
            }))
        });
        self.run(
            "正在读取世界…",
            async move { task.await?.map_err(|e| e.message) },
            cx,
        )
    }
    fn change_copy_mode(&mut self, playable: bool, cx: &mut Context<Self>) {
        if self.busy.is_none() && self.playable != playable {
            self.playable = playable;
            self.extras.clear();
            self.clear(cx)
        }
    }
    fn name(field: &Entity<InputState>, default: String, cx: &App) -> String {
        let s = field.read(cx).value();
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
        let name = Self::name(
            if mode == "playable" {
                &self.game_name
            } else {
                &self.folder_name
            },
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
        let name = Self::name(&self.incoming_name, "导入的世界".into(), cx);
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
        if let Some(plan) = &self.review {
            let label = match &**plan {
                Pending::Import(_) => "导入世界副本",
                Pending::Export(_) => "导出一份世界存档",
                Pending::Copy(r) => match r.destination() {
                    Destination::World { .. } => "复制到已有游戏",
                    Destination::Playable { .. } => "创建独立游戏副本",
                },
            };
            let locations = match &**plan {
                Pending::Copy(r) => {
                    let mut paths = vec![format!("原游戏　{}", r.source_directory().display())];
                    match r.destination() {
                        Destination::World { folder, .. } => paths.push(format!(
                            "新增存档　{}",
                            r.target_directory().join("saves").join(folder).display()
                        )),
                        Destination::Playable { .. } => {
                            if r.cross_instance() {
                                paths.push(format!("环境来源　{}", r.target_directory().display()));
                            }
                            if let Some(root) = r.new_game_root() {
                                paths.push(format!("新游戏位置　{}", root.display()));
                            }
                        }
                    }
                    paths
                }
                Pending::Import(r) => vec![format!("存档位置　{}", r.saves_directory().display())],
                Pending::Export(_) => list
                    .targets
                    .iter()
                    .find(|item| item.id == self.id)
                    .map(|i| vec![format!("原游戏　{}", i.game_dir.display())])
                    .unwrap_or_default(),
            };
            let mut head = ui::row().justify_between().child(ui::section(label));
            if !locations.is_empty() {
                head = head.child(
                    Button::new("review-locations")
                        .ghost()
                        .icon(ui::icon(assets::IconName::FolderOpen))
                        .label(if self.show_locations {
                            "收起位置"
                        } else {
                            "核对位置"
                        })
                        .tooltip(locations.join("\n"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_locations = !s.show_locations;
                            cx.notify()
                        })),
                );
            }
            let mut p = ui::panel(cx).child(head);
            if self.show_locations {
                p = p.child(
                    ui::column()
                        .gap_1()
                        .id("review-paths")
                        .test_support()
                        .role(Role::Group)
                        .aria_label(locations.join("\n"))
                        .children(locations.into_iter().map(|path| ui::note(path, cx))),
                );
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
                    let recipient = r.target();
                    let location = r.saves_directory().display().to_string();
                    let target = (list.label(recipient), crate::player::subtitle(recipient));
                    let from = if r.level().name.trim().is_empty() {
                        "未命名世界"
                    } else {
                        r.level().name.as_str()
                    };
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
                      .child(Input::new(&self.incoming_name).id("incoming-world-name").aria_label("存档文件夹名").disabled(busy));
                    "导入副本"
                }
                Pending::Export(r) => {
                    if let Some(item) = list.targets.iter().find(|item| item.id == self.id) {
                        p = p.child(ui::note(
                            format!("{} · {}", list.label(item), describe(item)),
                            cx,
                        ));
                    }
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
                    let recipient = r.target();
                    let from = r
                        .level()
                        .map(|level| level.name.clone())
                        .or_else(|| self.folder.clone())
                        .unwrap_or_else(|| "不带世界".to_owned());
                    let where_to = match r.destination() {
                        Destination::World { .. } => "存入游戏",
                        Destination::Playable { .. } => "游戏环境来自",
                    };
                    let mut source = ui::column()
                        .flex_1()
                        .gap_1()
                        .child(ui::section(from).truncate())
                        .child(ui::note(list.label(r.source()), cx).truncate());
                    if let Some(folder) = self.folder.as_ref() {
                        source = source.child(ui::note(format!("存档　{folder}"), cx).truncate());
                    }
                    p = p.child(
                        ui::row()
                            .gap_3()
                            .rounded(px(10.))
                            .p_3()
                            .bg(cx.theme().background)
                            .when_some(self.icon.as_ref(), |d, icon| {
                                d.child(img(icon.clone()).size(px(52.)).rounded(px(9.)))
                            })
                            .child(source)
                            .child(
                                ui::icon(assets::IconName::ArrowRight)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                ui::column()
                                    .gap_1()
                                    .flex_1()
                                    .child(ui::note(where_to, cx))
                                    .child(ui::section(list.label(recipient)).truncate())
                                    .child(ui::note(describe(recipient), cx)),
                            ),
                    );
                    let contents = if self.folder.is_some() {
                        "存档和附带资料"
                    } else {
                        "附带资料"
                    };
                    p = p.child(ui::note(
                        format!("{contents}　{} 个文件 · {}", r.files(), bytes(r.bytes())),
                        cx,
                    ));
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
                            p=p.child(format!("新游戏名称　{name}"))
                                .child(muted("另复制版本、依赖、模组、配置、脚本、资源包和光影，大小另计。缺失的依赖仍需补齐。",cx))
                                .child(muted("沿用原游戏的离线身份。不会复制其他世界、账号、启动命令和自定义参数。",cx));
                            if !extras.is_empty() {
                                p = p.child(muted(
                                    format!(
                                        "从原游戏附带　{}",
                                        extras.iter().cloned().collect::<Vec<_>>().join("、")
                                    ),
                                    cx,
                                ));
                            }
                            "确认新建游戏副本"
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
        } else if self.folder.is_some() {
            card = card.child(ui::note(
                "所选世界已找不到。请重新选择，或选「不带世界」只复制游戏。",
                cx,
            ));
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
                            list.label(i),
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
        let playable = self.folder.is_none() || self.playable;
        let valid = if self.folder.is_some() {
            current.is_some_and(|i| i.level.is_ok())
        } else {
            playable
        };
        let installed = target.is_some_and(|i| i.installed);
        let target_label = if playable {
            "使用哪份游戏的环境"
        } else {
            "存入哪份游戏"
        };
        let (field, field_id, field_label) = if playable {
            (&self.game_name, "game-copy-name", "新游戏名称")
        } else {
            (&self.folder_name, "world-copy-name", "新存档文件夹名")
        };
        let mut actions = ui::row().w_full().flex_wrap();
        if self.folder.is_some() {
            actions = actions
                .child(
                    ui::tab(
                        "copy-into-game",
                        "存入已有游戏",
                        assets::IconName::FolderInput,
                        !playable,
                        cx,
                    )
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.change_copy_mode(false, cx))),
                )
                .child(
                    ui::tab(
                        "copy-as-game",
                        "新建游戏副本",
                        assets::IconName::PackagePlus,
                        playable,
                        cx,
                    )
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.change_copy_mode(true, cx))),
                );
        } else {
            actions = actions.child(ui::section("新建游戏副本"));
        }
        actions=actions.child(ui::explain("copy-guide","怎样保留原世界",
            "只想多留一份存档，选「存入已有游戏」。想用另一套版本或模组试跑，选「新建游戏副本」。",
            "新游戏会复制所选游戏的环境，原游戏和存档保留。世界在不同版本间可能不兼容，先在副本中试用。",cx))
            .child(div().flex_1())
            .child(if playable{
                Button::new("preview-playable").primary().label("预览新游戏…")
                    .tooltip("查看将带走的环境和存档，确认后才创建游戏")
                    .disabled(busy||!valid||!installed)
                    .on_click(cx.listener(|s,_,_,cx|s.preview("playable",cx)))
            }else{
                Button::new("preview-world-only").primary().label("预览存档副本…")
                    .tooltip("向已有游戏添加新存档，保留原世界")
                    .disabled(busy||!valid||target.is_none())
                    .on_click(cx.listener(|s,_,_,cx|s.preview("world",cx)))
            });
        let mut copy = ui::panel(cx)
            .p_4()
            .when(compact, |d| d.py_2().gap_2())
            .child(actions)
            .child(
                ui::row()
                    .gap_4()
                    .child(
                        ui::column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(ui::note(target_label, cx))
                            .child(
                                Field::new(&self.targets)
                                    .accessibility_label(target_label)
                                    .disabled(busy),
                            ),
                    )
                    .child(
                        ui::column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(ui::note(field_label, cx))
                            .child(
                                Input::new(field)
                                    .id(field_id)
                                    .aria_label(field_label)
                                    .disabled(busy),
                            ),
                    ),
            );
        let explanation = match target {
            None => "选过的游戏已找不到，请重新选择。".to_owned(),
            Some(_) if playable && !installed => {
                "请先安装这份游戏，或换一份已安装的游戏。".to_owned()
            }
            Some(i) => {
                let operation = if self.folder.is_none() {
                    "只复制游戏环境和勾选的资料，不带世界。"
                } else if playable {
                    "把选中的世界放进新游戏，原游戏保持不变。"
                } else if self.extras.is_empty() {
                    "只新增存档，不覆盖已有世界。"
                } else {
                    "新增存档和勾选的资料，不覆盖已有世界。"
                };
                format!("{}  ·  {operation}", describe(i))
            }
        };
        copy = copy.child(ui::note(explanation, cx));
        if !list.extras.is_empty() && (playable || self.target != self.id) && target.is_some() {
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
                    if playable {
                        "也带上当前游戏中的这些资料（整个文件夹）"
                    } else {
                        "也带上当前游戏中的这些资料（整个文件夹）。同名资料会阻止复制。"
                    },
                    cx,
                ))
                .child(extras);
        }
        d.child(copy)
    }
}
