use super::*;

enum Outcome {
    Opened(Arc<Store>, Catalog, Result<Cycle, String>, Option<String>),
    Saved(Catalog, String),
    Restored(Published, String, String),
    Result(String, Option<PathBuf>),
    Cancel,
}

/// An action snapshots only the information it needs. In particular a restore
/// never reads the shelf again to choose a different destination, and a save
/// never carries the text in an unused password field onto the worker.
enum Job {
    Access(Access),
    Save {
        id: String,
        world: Box<World>,
        note: String,
        parent: Option<Box<Point>>,
    },
    Check,
    Extract(Box<Point>),
    Export(String),
    Restore {
        point: Box<Point>,
        target: Box<RecoveryTarget>,
        name: String,
    },
}
struct Access {
    create: bool,
    known: Option<HistoryPlace>,
    manual: Option<PathBuf>,
    base: Option<PathBuf>,
    password: String,
    skip_auto: bool,
}
impl Access {
    fn open(
        self,
        svc: &AppService,
        server: &Option<PathBuf>,
        picked: Option<PathBuf>,
    ) -> Result<Outcome, String> {
        let path = if self.create {
            let parent = if let Some(base) = self.base {
                if svc.history_destination().map_err(|e| e.message)?.as_ref() != Some(&base) {
                    return Err("备份位置已改变。请返回后重新选择。".into());
                }
                base
            } else {
                picked.ok_or("请选择保存位置")?
            };
            parent.join("YLMCL-History")
        } else if let Some(item) = self.known {
            item.checked_path().map_err(|e| e.message)?
        } else {
            self.manual.ok_or("请选择备份库")?
        };
        let path = svc.history_path(&path, self.create)?;
        external::outside_server(server, &path)?;
        if self.create {
            history::create(&path, &self.password)?;
        }
        let (repo, mut items) = Store::browse(&path, &self.password).map_err(|e| {
            if self.create {
                format!("备份库已创建，但还没有备份世界。请重新打开核对。{e}")
            } else {
                format!("未能打开备份库。请检查文件夹和口令。{e}")
            }
        })?;
        let warning = svc
            .remember_history_location(&repo)
            .err()
            .map(|e| format!("已打开，但未能记住这个位置。{}", e.message));
        let mut cycle = svc
            .history_preferences()
            .and_then(|base| Cycle::open(&repo, &base));
        if let Ok(c) = &mut cycle
            && !self.skip_auto
            && c.feeds().iter().any(|f| f.enabled)
        {
            items = match c.turn_catalog(&repo) {
                Ok(updated) => updated,
                Err(e) => {
                    c.report = format!("未能自动收录备份。{e}");
                    repo.catalog()?
                }
            };
        }
        Ok(Outcome::Opened(Arc::new(repo), items, cycle, warning))
    }
}

impl Job {
    fn prompt(&self) -> Option<&'static str> {
        match self {
            Self::Access(access) if access.create && access.base.is_none() => {
                Some("选择存放位置，将新建 YLMCL-History 文件夹")
            }
            Self::Export(_) => Some("选择保存位置，将新建 YLMCL-Portable 文件夹"),
            Self::Extract(_) => Some("选择保存位置，将新建 Recovered-World 文件夹"),
            _ => None,
        }
    }
    fn run(
        self,
        svc: &AppService,
        server: &Option<PathBuf>,
        store: Option<Arc<Store>>,
        path: Option<PathBuf>,
    ) -> Result<Outcome, String> {
        if let Self::Access(access) = self {
            return access.open(svc, server, path);
        }
        let repo = store.ok_or("请先打开备份库")?;
        match self {
            Self::Save {
                id,
                world,
                note,
                parent,
            } => {
                let (catalog, event) =
                    svc.backup_selected_world(&repo, &id, &world, &note, parent.as_deref())?;
                Ok(Outcome::Saved(catalog, event))
            }
            Self::Check => {
                repo.check()?;
                Ok(Outcome::Result(
                    "备份库中的文件校验通过。进入游戏前仍需核对版本和模组。".into(),
                    None,
                ))
            }
            Self::Export(password) => {
                let target =
                    svc.history_path(&path.ok_or("请选择保存位置")?.join("YLMCL-Portable"), true)?;
                if target.starts_with(repo.path()) {
                    return Err("请在原备份库之外选择保存位置。".into());
                }
                external::outside_server(server, &target)?;
                repo.export(&target, &password)?;
                Ok(Outcome::Result(
                    "全部备份已复制到新库，并用新口令重新打开校验。".into(),
                    Some(target),
                ))
            }
            Self::Extract(point) => {
                let dest = path.ok_or("请选择保存位置")?.join("Recovered-World");
                external::outside_server(server, &dest)?;
                let at = svc.extract_history(&repo, &point, &dest)?;
                Ok(Outcome::Result(
                    "文件已提取并校验。要在游戏里打开，请在「世界存档」中导入世界文件夹。".into(),
                    Some(at),
                ))
            }
            Self::Restore {
                point,
                target,
                name,
            } => {
                let result = svc.restore_reviewed_world(&repo, &point, &target, &name)?;
                Ok(Outcome::Restored(result, target.game().name.clone(), name))
            }
            Self::Access(_) => unreachable!(),
        }
    }
}
impl Panel {
    pub(super) fn prepare_target(&mut self, cx: &mut Context<Self>) {
        self.target.epoch += 1;
        self.target.review = None;
        self.message = None;
        cx.notify();
        let Some(id) = self.target.selected.clone() else {
            return;
        };
        let Some(game) = self.target.games.iter().find(|g| g.id == id).cloned() else {
            return;
        };
        let epoch = self.target.epoch;
        let playable = self.confirm == Some(Action::Play);
        let svc = self.svc.clone();
        let work = self.files.run(move || {
            let review = svc.review_recovery_target(&id, playable)?;
            let row = review.game();
            if row.name != game.name
                || row.game_dir != game.game_dir
                || row.components != game.components
                || row.identity != game.identity
            {
                return Err("目标游戏或所在目录已经变化，请刷新游戏库后再选择。".to_owned());
            }
            Ok(review)
        });
        cx.spawn(async move |weak, cx| {
            let r = work.await.and_then(|r| r);
            let _ = weak.update(cx, |s, cx| {
                if s.target.epoch == epoch
                    && matches!(s.confirm, Some(Action::Restore | Action::Play))
                {
                    s.target.review = Some(r);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn start_recovery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.target.games = self
            .owner
            .as_ref()
            .and_then(|v| v.upgrade())
            .and_then(|d| {
                let shelf = d.read(cx).shelf.as_ref()?;
                Some(
                    shelf
                        .rows
                        .iter()
                        .filter(|r| !r.instance.id.starts_with("trial-"))
                        .map(|r| r.instance.clone())
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.target.selected = self
            .world
            .as_ref()
            .filter(|context| !context.shared)
            .and_then(|context| {
                self.target
                    .games
                    .iter()
                    .find(|g| g.id == context.game.id && g.game_dir == context.game.game_dir)
                    .map(|g| g.id.clone())
            });
        self.target.name.update(cx, |s, cx| s.set_value("", w, cx));
        self.prepare_target(cx)
    }
    pub(super) fn restore_name(&self, cx: &App) -> String {
        let typed = self.target.name.read(cx).value();
        if !typed.trim().is_empty() {
            return typed.trim().to_owned();
        }
        let Some(p) = self.current() else {
            return String::new();
        };
        let name = if self.confirm == Some(Action::Play) {
            "恢复的游戏"
        } else {
            "恢复的世界"
        };
        format!("{name} {}", date(p).replace(':', "-"))
    }
    pub(super) fn begin(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.reset_feedback();
        self.focus.focus(w, cx);
        self.confirm = Some(action);
        match action {
            Action::Create | Action::Export => {
                self.password = secret(w, cx);
                self.repeat = secret(w, cx);
                self.history_base = if action == Action::Create {
                    self.places.create_under.clone()
                } else {
                    None
                };
                self.password.read(cx).focus_handle(cx).focus(w, cx);
            }
            Action::Restore | Action::Play => self.start_recovery(w, cx),
            Action::Save | Action::Continue => {
                self.note.update(cx, |v, cx| v.set_value("", w, cx));
            }
            _ => {}
        }
        cx.notify()
    }
    fn new_password(&self, cx: &App) -> Result<String, String> {
        let password = self.password.read(cx).value().to_string();
        history::validate_password(&password)?;
        if self.repeat.read(cx).value().as_ref() != password.as_str() {
            return Err("两次输入的备份口令不同，请重新核对。".into());
        }
        Ok(password)
    }
    fn job(&self, a: Action, cx: &App) -> Result<Job, String> {
        let point = || {
            self.visible_point()
                .cloned()
                .map(Box::new)
                .ok_or("请先选择一份备份。")
        };
        Ok(match a {
            Action::Create | Action::Open => {
                let create = a == Action::Create;
                let password = if create {
                    self.new_password(cx)?
                } else {
                    let pw = self.password.read(cx).value().to_string();
                    if pw.is_empty() {
                        return Err("请输入创建这个备份库时使用的口令。".into());
                    }
                    pw
                };
                Job::Access(Access {
                    create,
                    password,
                    known: self.known.clone(),
                    manual: self.incoming_repository.clone(),
                    base: self.history_base.clone(),
                    skip_auto: self.skip_auto,
                })
            }
            Action::Save | Action::Continue => {
                let context = self
                    .world
                    .as_ref()
                    .filter(|v| !v.shared)
                    .ok_or("请从游戏中选择一个独立的存档")?;
                let world = context.source.clone().ok_or("请选择要备份的存档")?;
                Job::Save {
                    id: context.game.id.clone(),
                    world: Box::new(world),
                    note: self.note.read(cx).value().to_string(),
                    parent: if a == Action::Continue {
                        Some(point()?)
                    } else {
                        None
                    },
                }
            }
            Action::Check => Job::Check,
            Action::Extract => Job::Extract(point()?),
            Action::Export => Job::Export(self.new_password(cx)?),
            Action::Restore | Action::Play => {
                let target = self
                    .target
                    .review
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .filter(|t| {
                        t.creates_game() == (a == Action::Play)
                            && Some(&t.game().id) == self.target.selected.as_ref()
                    })
                    .ok_or("请重新选择恢复目标")?;
                let name = self.restore_name(cx);
                target.preview_path(&name)?;
                Job::Restore {
                    point: point()?,
                    target: Box::new(target.clone()),
                    name,
                }
            }
        })
    }
    pub(super) fn act(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !matches!(a, Action::Open | Action::Check | Action::Extract) && self.confirm != Some(a) {
            self.begin(a, w, cx);
            return;
        }
        self.reset_feedback();
        let job = match self.job(a, cx) {
            Ok(job) => job,
            Err(e) => {
                self.message = Some(Err(e));
                cx.notify();
                return;
            }
        };
        let choose = job.prompt().map(|text| {
            crate::intake::select(
                cx,
                None,
                PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(text.into()),
                },
            )
        });
        let files = self.files.clone();
        let svc = self.svc.clone();
        let server = self.external.server.clone();
        let store = self.store.clone();
        self.focus.focus(w, cx);
        self.password = secret(w, cx);
        self.repeat = secret(w, cx);
        self.busy = true;
        self.progress = Some(a.progress());
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            let work = async move {
                let path = if let Some(rx) = choose {
                    let Some(p) = rx.await?.and_then(|v| v.into_iter().next()) else {
                        return Ok(Outcome::Cancel);
                    };
                    Some(p)
                } else {
                    None
                };
                files
                    .run(move || job.run(&svc, &server, store, path))
                    .await?
            };
            let result = work.await;
            if let Ok(Outcome::Restored(applied, _, _)) = &result
                && let Some(owner) = owner
            {
                // Finish the desktop read before the save panel updates its inputs.
                // The manager may have been replaced while the restore was running.
                let active = owner
                    .update(cx, |desktop, _| {
                        let _ = desktop.send.send(Event::RefreshShelf);
                        desktop.manager.clone()
                    })
                    .ok()
                    .flatten();
                if !applied.created
                    && let Some(folder) = applied.path.file_name().and_then(|v| v.to_str())
                    && let Some(manager) = active
                {
                    manager.update(cx, |m, cx| {
                        if m.instance_id() == applied.instance_id {
                            m.recovered_world(folder.to_owned(), cx)
                        }
                    });
                }
            }
            let _ = view.update(cx, |s, cx| s.finish(result, cx));
        })
        .detach();
        cx.notify()
    }
    fn finish(&mut self, result: Result<Outcome, String>, cx: &mut Context<Self>) {
        self.busy = false;
        self.progress = None;
        self.top();
        match result {
            Err(e) => self.message = Some(Err(e)),
            Ok(Outcome::Cancel) => {}
            Ok(Outcome::Opened(repo, c, cycle, warning)) => {
                self.incoming_repository = None;
                self.dropped = false;
                self.known = None;
                self.skip_auto = false;
                self.opening_existing = false;
                self.store = Some(repo);
                self.confirm = None;
                self.message = warning.map(Err);
                match cycle {
                    Ok(cycle) => self.cycle = Some(cycle),
                    Err(e) => {
                        self.message =
                            Some(Err(format!("备份库已打开，但无法管理自动收录的来源。{e}")))
                    }
                }
                self.select(c, cx);
                if self
                    .world
                    .as_ref()
                    .is_some_and(|v| v.intent == Intent::Backup)
                    && self.source().is_some()
                {
                    // Creating the empty vault never publishes a save.
                    // Recording a world is a separate, explicit choice.
                    self.confirm = Some(Action::Save)
                }
            }
            Ok(Outcome::Saved(c, event)) => {
                self.confirm = None;
                self.select_saved(c, event, cx);
                self.message = Some(Ok("已备份并核对世界文件。以后可按时间找回这次进度。".into()));
            }
            Ok(Outcome::Result(message, path)) => {
                self.confirm = None;
                self.output = path;
                self.message = Some(Ok(message));
            }
            Ok(Outcome::Restored(result, target, title)) => {
                self.confirm = None;
                let label = if result.created {
                    format!("「{title}」已加入游戏库。检查模组后再开始游玩。")
                } else {
                    format!(
                        "已将「{title}」添加到「{target}」。进入单人游戏，按文件夹名辨认这份存档。"
                    )
                };
                self.message = Some(Ok(label));
                self.output = Some(result.path);
            }
        }
        cx.notify();
    }
}
