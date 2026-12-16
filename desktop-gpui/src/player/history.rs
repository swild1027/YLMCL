//! Foreground, explicit operations only. No repository scan at launcher startup.
mod external;
mod lifecycle;
use crate::{
    Desktop, Event,
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
    settings::muted,
    transfers::bytes,
    ui,
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    *,
};
use history::external::lifecycle::{Cycle, Review};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::{
    AppService,
    history::{self, Catalog, Point, Scope, Store},
};
use ylmcl_contract::InstanceSummary;
type ContextWorld = (String, Option<String>, Option<InstanceSummary>);
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Create,
    Open,
    Save,
    Continue,
    Check,
    Extract,
    Export,
    Restore,
    Play,
}
impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::Create => "新建仓库…",
            Self::Open => "打开已有仓库…",
            Self::Save => "新建独立历史",
            Self::Continue => "沿用所选历史",
            Self::Check => "校验全部数据",
            Self::Extract => "取回普通目录…",
            Self::Export => "迁出全部历史…",
            Self::Restore => "恢复为新世界",
            Self::Play => "创建长期副本",
        }
    }
}
struct Panel {
    // Keep a stable focus target while the dialog changes its controls.
    focus: FocusHandle,
    history_base: Option<PathBuf>,
    incoming_repository: Option<PathBuf>,
    opening_existing: bool,
    svc: Arc<AppService>,
    files: FileWork,
    owner: Option<WeakEntity<Desktop>>,
    skip_auto: bool,
    cycle: Option<Cycle>,
    managing: bool,
    review: Option<Review>,
    lineage: std::collections::BTreeSet<String>,
    lineage_page: usize,
    external: external::Browser,
    world: Option<ContextWorld>,
    store: Option<Arc<Store>>,
    catalog: Option<Catalog>,
    selected: Option<String>,
    scope: Scope,
    picker: Picker,
    _sub: Subscription,
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    note: Entity<InputState>,
    name: Entity<InputState>,
    busy: bool,
    confirm: Option<Action>,
    message: Option<Result<String, String>>,
    output: Option<PathBuf>,
}
enum Outcome {
    Opened(Arc<Store>, Catalog, Result<Cycle, String>),
    Saved(Catalog),
    Result(String, Option<PathBuf>),
    Cancel,
}
fn secret(w: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).placeholder("恢复口令").masked(true))
}
pub(crate) fn open(
    svc: Arc<AppService>,
    files: FileWork,
    owner: WeakEntity<Desktop>,
    world: Option<ContextWorld>,
    w: &mut Window,
    cx: &mut App,
) {
    show(svc, files, Some(owner), world, None, w, cx);
}
pub(crate) fn open_server(
    svc: Arc<AppService>,
    files: FileWork,
    root: PathBuf,
    w: &mut Window,
    cx: &mut App,
) {
    show(svc, files, None, None, Some(root), w, cx);
}
pub(crate) fn dropped(
    svc: Arc<AppService>,
    files: FileWork,
    owner: WeakEntity<Desktop>,
    path: PathBuf,
    kind: ylmcl_app::intake::Kind,
    w: &mut Window,
    cx: &mut App,
) {
    let panel = show(svc, files, Some(owner), None, None, w, cx);
    panel.update(cx, |s, cx| {
        if kind == ylmcl_app::intake::Kind::Repository {
            s.incoming_repository = Some(path);
            s.skip_auto = true;
            cx.notify()
        } else {
            s.review_dropped(path, kind, cx)
        }
    });
}
fn show(
    svc: Arc<AppService>,
    files: FileWork,
    owner: Option<WeakEntity<Desktop>>,
    world: Option<ContextWorld>,
    server: Option<PathBuf>,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Panel> {
    let panel = cx.new(|cx| {
        let picker = picker::new(w, cx);
        let sub = cx.subscribe(&picker, |s: &mut Panel, _, e: &Confirm, cx| {
            if !s.busy {
                s.selected = Some(e.0.clone());
                s.confirm = None;
                s.message = None;
                s.output = None;
                cx.notify()
            }
        });
        Panel {
            focus: cx.focus_handle(),
            history_base: None,
            incoming_repository: None,
            opening_existing: false,
            svc,
            files,
            owner,
            skip_auto: false,
            cycle: None,
            managing: false,
            review: None,
            lineage: Default::default(),
            lineage_page: 0,
            external: external::Browser::new(server, w, cx),
            world,
            store: None,
            catalog: None,
            selected: None,
            scope: Scope::All,
            picker,
            _sub: sub,
            password: secret(w, cx),
            repeat: secret(w, cx),
            note: cx.new(|cx| InputState::new(w, cx).placeholder("恢复点备注（可选）")),
            name: cx.new(|cx| InputState::new(w, cx).placeholder("新世界文件夹或长期副本名称")),
            busy: false,
            confirm: None,
            message: None,
            output: None,
        }
    });
    let result = panel.clone();
    w.open_dialog(cx, move |dlg, _, cx| {
        let idle = !panel.read(cx).busy;
        dlg.title("世界历史")
            .centered()
            .w(px(720.))
            .keyboard(idle)
            .overlay_closable(false)
            .close_button(idle)
            .child(panel.clone())
    });
    result
}
fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn date(p: &Point) -> String {
    history_time(p.record.captured_ms)
}
fn history_time(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| format!("{ms} ms"))
}
impl Panel {
    fn current(&self) -> Option<&Point> {
        self.catalog
            .as_ref()?
            .points
            .iter()
            .find(|p| Some(&p.record.event) == self.selected.as_ref())
    }
    fn act(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.message = None;
        self.output = None;
        if !matches!(a, Action::Open | Action::Check | Action::Extract) && self.confirm != Some(a) {
            if a == Action::Create {
                self.password = secret(w, cx);
                self.repeat = secret(w, cx);
                self.history_base = self
                    .svc
                    .history_destination()
                    .ok()
                    .flatten()
                    .filter(|p| !p.join("YLMCL-History").exists());
            }
            self.confirm = Some(a);
            if matches!(a, Action::Create | Action::Export) {
                self.password.read(cx).focus_handle(cx).focus(w, cx);
            } else {
                self.focus.focus(w, cx);
            }
            cx.notify();
            return;
        }
        let password = self.password.read(cx).value().to_string();
        if matches!(a, Action::Create | Action::Export) {
            let problem = history::validate_password(&password).err().or_else(|| {
                (self.repeat.read(cx).value().as_ref() != password.as_str())
                    .then(|| "两次口令不一致".into())
            });
            if let Some(e) = problem {
                self.message = Some(Err(e));
                cx.notify();
                return;
            }
        }
        let title = self.name.read(cx).value().trim().to_owned();
        if matches!(a, Action::Play | Action::Restore) && title.is_empty() {
            self.message = Some(Err("请填写新名称".into()));
            cx.notify();
            return;
        }
        let prompt = match a {
            Action::Open => Some("选择历史仓库目录"),
            Action::Create if self.history_base.is_none() => {
                Some("选择父目录，将新建 YLMCL-History")
            }
            Action::Export => Some("选择父目录，将新建 YLMCL-Portable"),
            Action::Extract => Some("选择父目录，将新建 Recovered-World"),
            _ => None,
        };
        let history_base = self.history_base.clone();
        let choose = prompt.map(|p| {
            let supplied = if a == Action::Open {
                self.incoming_repository.clone()
            } else {
                None
            };
            crate::intake::select(
                cx,
                supplied,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(p.into()),
                },
            )
        });
        let skip_auto = self.skip_auto;
        let server = self.external.server.clone();
        let store = self.store.clone();
        let svc = self.svc.clone();
        let world = self.world.clone();
        let files = self.files.clone();
        let point = self.current().cloned();
        let note = self.note.read(cx).value().to_string();
        self.focus.focus(w, cx);
        self.password = secret(w, cx);
        self.repeat = secret(w, cx);
        self.busy = true;
        self.confirm = None;
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            let work = async move {
                let routed = a == Action::Create && history_base.is_some();
                let mut path = history_base.unwrap_or_default();
                if let Some(rx) = choose {
                    let Some(p) = rx.await?.and_then(|v| v.into_iter().next()) else {
                        return Ok(Outcome::Cancel);
                    };
                    path = p;
                }
                files
                    .run(move || -> Result<Outcome, String> {
                        if matches!(a, Action::Open | Action::Create) {
                            if a == Action::Create {
                                if routed
                                    && svc.history_destination().map_err(|e| e.message)?.as_ref()
                                        != Some(&path)
                                {
                                    return Err("历史库目标目录已改变，请重新确认".into());
                                }
                                path.push("YLMCL-History")
                            }
                            let path = svc.history_path(&path, a == Action::Create)?;
                            external::outside_server(&server, &path)?;
                            if a == Action::Create {
                                history::create(&path, &password)?;
                            }
                            let (repo, mut items) = Store::browse(&path, &password)?;
                            let _ = svc.remember_history_location(&repo);
                            let mut cycle = svc
                                .history_preferences()
                                .and_then(|base| Cycle::open(&repo, &base));
                            if let Ok(c) = &mut cycle
                                && !skip_auto
                                && c.feeds().iter().any(|f| f.enabled)
                            {
                                items = match c.turn_catalog(&repo) {
                                    Ok(updated) => updated,
                                    Err(e) => {
                                        c.report = format!("自动接收未完成：{e}");
                                        repo.catalog()?
                                    }
                                };
                            }
                            return Ok(Outcome::Opened(Arc::new(repo), items, cycle));
                        }
                        let repo = store.ok_or("请先打开仓库")?;
                        match a {
                            Action::Save | Action::Continue => {
                                let (id, Some(folder), _) = world.ok_or("请从世界页选择存档")?
                                else {
                                    return Err("请选择世界".into());
                                };
                                let parent = if a == Action::Continue {
                                    Some(point.as_ref().ok_or("请选择来源点")?)
                                } else {
                                    None
                                };
                                Ok(Outcome::Saved(
                                    svc.capture_history(&repo, &id, &folder, &note, parent)?,
                                ))
                            }
                            Action::Check => {
                                repo.check()?;
                                Ok(Outcome::Result(
                                    "已校验全部仓库数据。游戏兼容性需另行确认。".into(),
                                    None,
                                ))
                            }
                            Action::Export => {
                                let target =
                                    svc.history_path(&path.join("YLMCL-Portable"), true)?;
                                if target.starts_with(repo.path()) {
                                    return Err("迁出位置必须在原仓库之外".into());
                                }
                                external::outside_server(&server, &target)?;
                                repo.export(&target, &password)?;
                                Ok(Outcome::Result(
                                    "已使用新口令重新打开并完成全量校验。".into(),
                                    Some(target),
                                ))
                            }
                            Action::Extract => {
                                external::outside_server(&server, &path.join("Recovered-World"))?;
                                let p = svc.extract_history(
                                    &repo,
                                    &point.ok_or("未选择历史")?,
                                    &path.join("Recovered-World"),
                                )?;
                                Ok(Outcome::Result(
                                    "已取回全部存档资料并核对文件摘要。".into(),
                                    Some(p),
                                ))
                            }
                            Action::Restore | Action::Play => {
                                let (_, _, Some(target)) = world.ok_or("请从世界页选择目标")?
                                else {
                                    return Err("请选择目标实例".into());
                                };
                                let r = svc.recover_history(
                                    &repo,
                                    &point.ok_or("请选择恢复点")?,
                                    &target.id,
                                    &title,
                                    a == Action::Play,
                                )?;
                                Ok(Outcome::Result(
                                    if r.created {
                                        "长期副本已加入实例库。"
                                    } else {
                                        "已恢复到新目录，请刷新世界列表。"
                                    }
                                    .into(),
                                    Some(r.path),
                                ))
                            }
                            _ => unreachable!(),
                        }
                    })
                    .await?
            };
            let result = work.await;
            if matches!(a, Action::Play | Action::Restore)
                && result.is_ok()
                && let Some(owner) = owner
            {
                let _ = owner.update(cx, |d, _| {
                    let _ = d.send.send(Event::RefreshShelf);
                });
            }
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Outcome::Cancel) => {}
                    Err(e) => s.message = Some(Err(e)),
                    Ok(Outcome::Result(msg, path)) => {
                        s.message = Some(Ok(msg));
                        s.output = path;
                    }
                    Ok(Outcome::Opened(repo, c, cycle)) => {
                        match cycle {
                            Ok(v) => s.cycle = Some(v),
                            Err(e) => s.message = Some(Err(format!("自动归档不可用：{e}"))),
                        }
                        s.incoming_repository = None;
                        s.store = Some(repo);
                        s.select(c);
                    }
                    Ok(Outcome::Saved(c)) => {
                        s.select(c);
                        s.message = Some(Ok("离线点已保存，世界文件已解包核对。".into()));
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn select(&mut self, c: Catalog) {
        self.selected = c.points.first().map(|v| v.record.event.clone());
        self.catalog = Some(c);
    }
    fn button(&self, a: Action, cx: &Context<Self>) -> Button {
        Button::new(a.title())
            .outline()
            .label(a.title())
            .tooltip(match a {
                Action::Check => "读取并核对整个历史库，数据多时需要较长时间",
                Action::Export => "把已发布的历史和恢复说明完整写入新的加密仓库",
                Action::Open => "打开已有历史库。文件夹和口令都由你保管",
                Action::Create => "在空目录中创建独立加密的世界历史库",
                Action::Continue => "沿用所选恢复点的来源关系。切换了世界或副本时，请先核对来源",
                Action::Save => "为当前存档新建历史，不会合并其他同名世界",
                Action::Extract => "取回可直接查看的完整文件。多世界归档也会保留附带资料",
                Action::Restore => "只把这个世界恢复到目标游戏中，另取新文件夹名",
                Action::Play => "同时准备游戏环境和世界，作为独立实例继续游玩",
            })
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, w, cx| s.act(a, w, cx)))
    }
    fn credentials(&self, d: Stateful<Div>, repeat: bool, cx: &App) -> Stateful<Div> {
        let mut d = d.child(
            Input::new(&self.password)
                .id("history-secret")
                .aria_label("恢复口令")
                .disabled(self.busy),
        );
        if repeat {
            d = d
                .child("再次输入恢复口令")
                .child(
                    Input::new(&self.repeat)
                        .id("history-repeat")
                        .aria_label("再次输入恢复口令")
                        .disabled(self.busy),
                )
                .child(muted(
                    "两次输入相同的新口令，至少 16 个字符。请另行保管，丢失后无法找回。",
                    cx,
                ))
        }
        d
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = div()
            .id("history-body")
            .track_focus(&self.focus)
            .max_h(w.viewport_size().height * 0.68)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3();
        if self.confirm.is_none() && !self.managing {
            d = d.child(self.source_tabs(cx));
        }
        if let Some(root) = &self.incoming_repository {
            d = d
                .child(
                    ui::row()
                        .child(
                            ui::note(format!("已选择  {}", root.display()), cx)
                                .flex_1()
                                .truncate(),
                        )
                        .child(
                            Button::new("clear-dropped-history")
                                .ghost()
                                .label("取消选择")
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.focus.focus(w, cx);
                                    s.incoming_repository = None;
                                    s.opening_existing = false;
                                    s.password = secret(w, cx);
                                    s.external.clear_secret(w, cx);
                                    s.skip_auto = false;
                                    s.message = None;
                                    cx.notify()
                                })),
                        ),
                )
                .child(ui::note(
                    "本机历史库可在下方输入恢复口令。第三方仓库请在「外部来源」中选择 Restic。",
                    cx,
                ));
        }
        if let Some((_, folder, target)) = &self.world {
            let current = folder.as_deref().unwrap_or("未选择存档");
            d = d.child(
                ui::row()
                    .flex_wrap()
                    .child(ui::tag("当前世界", cx.theme().primary))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(current.to_owned()),
                    )
                    .children(target.as_ref().map(|i| {
                        ui::note(
                            format!("恢复目标　{} · {}", i.name, crate::player::subtitle(i)),
                            cx,
                        )
                    })),
            );
        }
        if self.busy {
            d = d.child("正在处理，完成前请勿关闭启动器或修改世界…");
        }
        if let Some(msg) = &self.message {
            d = d.child(match msg {
                Ok(m) => div().child(m.clone()),
                Err(e) => ui::message(e.clone(), true, cx),
            })
        }
        if let Some(path) = self.output.clone() {
            d = d.child(muted(path.display().to_string(), cx)).child(
                Button::new("history-locate")
                    .ghost()
                    .label("定位结果")
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            )
        }
        if self.external.visible {
            return d.child(self.source_view(w, cx));
        }
        if let Some(a) = self.confirm {
            if matches!(a, Action::Create | Action::Export) {
                d = d.child(if a == Action::Create {
                    "创建加密历史库"
                } else {
                    "导出全部已保存的历史，单独设置恢复口令"
                });
                if a == Action::Create
                    && let Some(path) = &self.history_base
                {
                    d = d.child(muted(
                        format!("新历史库将保存在 {}", path.join("YLMCL-History").display()),
                        cx,
                    ));
                }
                if a == Action::Create && self.history_base.is_none() {
                    d = d.child(ui::note(
                        "下一步选择存放位置，新建 YLMCL-History 文件夹。",
                        cx,
                    ));
                }
                d = self.credentials(d, true, cx);
            } else if matches!(a, Action::Restore | Action::Play) {
                if let (Some(p), Some((_, _, Some(i)))) = (self.current(), &self.world) {
                    let source = &p.record.origin;
                    d=d.child(ui::section(format!("恢复「{}」",source.title)))
                        .child(ui::note(format!("来源　{} / {} · 副本 {} · {}",source.instance_name,source.folder,source.copy_id,date(p)), cx))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("目标　{} · {}",i.name,crate::player::subtitle(i))))
                        .child(ui::note(i.game_dir.display().to_string(),cx))
                        .child(ui::message("另存世界，不会覆盖已有存档。请核对游戏、加载器与模组，版本不匹配可能导致物品丢失。",true,cx));
                    if matches!(&p.record.evidence,history::Evidence::ArchiveV1(v) if v.roots.len()==1 && !v.roots[0].is_empty())
                    {
                        d = d.child(muted(
                            format!(
                                "会读取并核对完整归档（共 {}），仅将世界文件写入恢复目录。",
                                bytes(p.record.logical)
                            ),
                            cx,
                        ));
                    }
                    if a == Action::Play {
                        d = d.child(muted(
                            "新建普通实例，使用目标当前运行材料和离线身份，不保证还原原始整合包。",
                            cx,
                        ));
                    }
                    d = d.child(
                        Input::new(&self.name)
                            .id("history-name")
                            .aria_label("新名称"),
                    );
                }
            } else {
                if let Some((_, Some(folder), _)) = &self.world {
                    d = d.child(format!(
                        "离线保存「{folder}」· 仅世界目录，不含运行锁、外部数据库和实例配置"
                    ));
                }
                if a == Action::Continue {
                    if let (Some(p), Some((id, Some(folder), _))) = (self.current(), &self.world) {
                        let o = &p.record.origin;
                        let same = o.instance == *id && o.folder == *folder;
                        d = d.child(muted(
                            format!(
                                "来源点 {} · {} / {}。{}",
                                date(p),
                                o.instance_name,
                                o.folder,
                                if same {
                                    "请确认仍是同一世界，若已替换请另建历史。"
                                } else {
                                    "将建立独立副本分支，请确认来源关系。"
                                }
                            ),
                            cx,
                        ));
                    }
                } else {
                    d = d.child(muted("分配新的世界与副本编号，已有历史保留。", cx))
                }
                d = d.child(
                    Input::new(&self.note)
                        .id("history-note")
                        .aria_label("恢复点备注"),
                );
            }
            return d.child(
                row()
                    .child(
                        Button::new("history-confirm")
                            .primary()
                            .label(match a {
                                Action::Create if self.history_base.is_none() => "选择保存位置…",
                                Action::Create => "确认创建",
                                _ => a.title(),
                            })
                            .on_click(cx.listener(move |s, _, w, cx| s.act(a, w, cx))),
                    )
                    .child(Button::new("history-back").ghost().label("取消").on_click(
                        cx.listener(|s, _, w, cx| {
                            s.focus.focus(w, cx);
                            s.confirm = None;
                            s.message = None;
                            s.password = secret(w, cx);
                            s.repeat = secret(w, cx);
                            cx.notify()
                        }),
                    )),
            );
        }
        let (Some(c), Some(repo)) = (&self.catalog, &self.store) else {
            let dropped = self.incoming_repository.is_some();
            if !self.opening_existing && !dropped {
                return d.child(ui::row().gap_4()
                    .child(img(crate::art::landmark("history")).size(px(80.)).object_fit(ObjectFit::Contain))
                    .child(ui::column().flex_1().gap_1()
                        .child(ui::section("留住世界的每个时刻"))
                        .child(ui::note("把不同时间的存档放进独立的加密历史库。以后可以取回一份副本，继续探索。",cx))))
                    .child(row()
                        .child(self.button(Action::Create,cx).primary().label("新建历史库…")
                            .icon(ui::icon(assets::IconName::Plus)))
                        .child(Button::new("history-existing").outline().label("打开已有历史库")
                            .icon(ui::icon(assets::IconName::FolderOpen))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s,_,w,cx|{
                                s.opening_existing=true;
                                s.password.read(cx).focus_handle(cx).focus(w,cx);
                                s.message=None;
                                cx.notify()
                            }))));
            }
            d=d.child(ui::row()
                .child(ui::section("打开已有历史库"))
                .child(ui::explain("history-ownership","恢复口令",
                    "解锁时使用建库时设置的口令。登录游戏账号无法找回口令。",
                    "请另行保管口令，并在另一块磁盘上留一份副本。换机时可使用 YLMCL 或 restic 独立恢复。",cx)));
            if !dropped {
                d = d.child(ui::note("输入恢复口令，再选择历史库所在的文件夹。", cx));
            }
            d=self.credentials(d,false,cx)
                .child(gpui_kit::component::checkbox::Checkbox::new("skip-archive")
                    .checked(self.skip_auto)
                    .label("跳过这次自动收录")
                    .tooltip("有订阅时，解锁会接收符合条件的第三方归档。勾选只跳过本次，不会停用订阅。")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, on, _, cx| {
                        s.skip_auto = *on;
                        cx.notify()
                    })))
                .child(ui::note(if self.skip_auto{"本次解锁不会接收订阅中的备份。"}else{"如已开启备份订阅，解锁时会自动收录新备份。"},cx));
            let mut actions = row().child(
                self.button(Action::Open, cx)
                    .primary()
                    .label(if dropped {
                        "解锁历史库"
                    } else {
                        "选择历史库并解锁…"
                    })
                    .icon(ui::icon(assets::IconName::FolderOpen)),
            );
            if !dropped {
                actions = actions.child(
                    Button::new("history-return")
                        .ghost()
                        .label("返回")
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.focus.focus(w, cx);
                            s.opening_existing = false;
                            s.password = secret(w, cx);
                            s.skip_auto = false;
                            s.message = None;
                            cx.notify()
                        })),
                );
            }
            return d.child(actions);
        };
        d = d.child(muted(
            format!(
                "{} · {} 个点 · 仓库文件合计 {}",
                repo.path().display(),
                c.points.len(),
                bytes(c.bytes)
            ),
            cx,
        ));
        if let Some(cycle) = &self.cycle {
            if !cycle.report.is_empty() {
                d = d.child(muted(cycle.report.clone(), cx));
            }
            if self.managing {
                return d.child(self.lifecycle(cycle, c, cx));
            }
            d = d.child(
                Button::new("history-management")
                    .outline()
                    .label("自动归档与空间管理")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.managing = true;
                        cx.notify()
                    })),
            );
        }
        let selected = self.current();
        if let Some(reference) = selected {
            let mut filters = row();
            for (scope, label) in [
                (Scope::All, "全部世界"),
                (Scope::World, "同一世界"),
                (Scope::Copy, "当前副本"),
            ] {
                let count = c
                    .points
                    .iter()
                    .filter(|item| scope.includes(&reference.record, &item.record))
                    .count();
                filters = filters.child(
                    Button::new(label)
                        .outline()
                        .label(format!("{label} {count}"))
                        .disabled(self.busy || self.scope == scope)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.scope = scope;
                            cx.notify()
                        })),
                );
            }
            d = d.child(filters);
        }
        let choices = c
            .points
            .iter()
            .filter(|p| selected.is_none_or(|v| self.scope.includes(&v.record, &p.record)))
            .map(|p| {
                Choice::new(
                    &p.record.event,
                    format!(
                        "{} · {} · {}",
                        date(p),
                        p.record.origin.title,
                        p.record.note
                    ),
                    format!(
                        "{} / {} · 副本 {}",
                        p.record.origin.instance_name,
                        p.record.origin.folder,
                        p.record.origin.copy_id
                    ),
                )
            })
            .collect();
        picker::sync(&self.picker, choices, self.selected.as_ref(), w, cx);
        if let Some(p) = self.current() {
            let o = &p.record.origin;
            let single = match &p.record.evidence {
                history::Evidence::OfflineWorldV1 => true,
                history::Evidence::ArchiveV1(meta) => meta.roots.len() == 1,
            };
            let mut actions = row().child(self.button(Action::Extract, cx));
            if single && let Some((_, _, Some(i))) = &self.world {
                actions = actions.child(self.button(Action::Restore, cx));
                if i.installed {
                    actions = actions.child(self.button(Action::Play, cx));
                }
            }
            d = d
                .child(
                    Field::new(&self.picker)
                        .accessibility_label("选择恢复点")
                        .disabled(self.busy),
                )
                .child(actions.child(ui::explain("history-restore-guide","取回与恢复","取回可得到普通文件，恢复则把一个世界放进游戏。","从游戏的世界页选择目标后，还可以创建长期副本。多世界归档先完整取回，避免误选世界。",cx)))
                .child(
                    ui::panel(cx)
                        .p_3()
                        .gap_1()
                        .child(
                            ui::row()
                                .flex_wrap()
                                .child(ui::tag(
                                    match &p.record.evidence {
                                        history::Evidence::OfflineWorldV1 => "离线世界",
                                        history::Evidence::ArchiveV1(_) => "归档副本",
                                    },
                                    cx.theme().primary,
                                ))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(o.title.clone()),
                                )
                                .child(ui::note(date(p), cx)),
                        )
                        .child(ui::note(
                            format!("{} / {} · 副本 {}", o.instance_name, o.folder, o.copy_id),
                            cx,
                        ))
                        .child(ui::note(
                            o.components
                                .iter()
                                .map(|(a, b)| format!("{a} {b}"))
                                .collect::<Vec<_>>()
                                .join(" · "),
                            cx,
                        ))
                        .child(ui::note(
                            format!(
                                "{} 个文件 · 原始 {} · 新增块 {} · 已核对内容，未验证游戏内一致性",
                                p.record.files,
                                bytes(p.record.logical),
                                bytes(p.packed)
                            ),
                            cx,
                        )),
                );
            match &p.record.evidence {
                history::Evidence::OfflineWorldV1 => {
                    d = d.child(muted("保存时间取自离线收录，范围为世界目录。", cx));
                }
                history::Evidence::ArchiveV1(meta) => {
                    d = d.child(muted(external::details(meta), cx));
                    if let Some(r) = &meta.automatic {
                        d = d.child(muted(
                            format!(
                                "自动收录 · 来源 ZIP {} · {}",
                                bytes(r.bytes),
                                if self.cycle.as_ref().is_some_and(|v| v.pinned(p)) {
                                    "已固定"
                                } else {
                                    "未固定"
                                }
                            ),
                            cx,
                        ));
                    }
                    d=d.child(muted("时间轴为收录时间。完整取回保留全包；恢复进实例只使用单个世界，附带资料另行取回。",cx));
                }
            };
            let count = c
                .points
                .iter()
                .filter(|item| Scope::Copy.includes(&p.record, &item.record))
                .count();
            let lineage = o
                .parent
                .as_ref()
                .and_then(|id| c.points.iter().find(|old| &old.record.event == id))
                .map(|old| format!(" · 来源 {} / {}", old.record.origin.title, date(old)))
                .unwrap_or_default();
            d = d.child(muted(format!("此副本共 {count} 个恢复点{lineage}"), cx));
        } else {
            d = d.child("尚无恢复点。")
        }
        if let Some((_, Some(folder), _)) = &self.world {
            let mut controls = row().child(self.button(Action::Save, cx));
            if self.current().is_some() {
                controls = controls.child(self.button(Action::Continue, cx))
            }
            d = d.child(format!("当前世界 · {folder}")).child(controls);
        } else if self.external.server.is_none() {
            d = d.child(muted(
                "在实例的世界页选择世界即可取点，选择目标环境后可恢复为可玩副本。",
                cx,
            ))
        }
        if self.external.server.is_some() {
            d = d.child(muted(
                "这是独立归档库。原服回退点和整服备份仍由服主工作台管理，不覆盖运行目录。",
                cx,
            ));
        }
        d.child(
            row()
                .child(self.button(Action::Check, cx))
                .child(self.button(Action::Export, cx)),
        )
    }
}
