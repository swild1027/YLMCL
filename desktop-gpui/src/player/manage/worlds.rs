//! Single-player saves. Selecting a world, making a copy and restoring a
//! backup are separate decisions. Absence of a save never means "clone game".
mod browse;
mod copy;
mod review;
mod scenery;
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
    input::{Input, InputEvent, InputState},
};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::PathBuf,
};
use ylmcl_app::{
    export_selection::Review,
    saves::{CopyReview, Destination, Incoming, Published, World},
};
use ylmcl_contract::InstanceSummary;

fn world_title(world: &World) -> String {
    world
        .level
        .as_ref()
        .ok()
        .map(|l| l.name.trim())
        .filter(|v| !v.is_empty())
        .unwrap_or(&world.folder)
        .to_owned()
}
struct List {
    shared: bool,
    worlds: Vec<World>,
    landmarks: Vec<usize>,
    targets: Vec<InstanceSummary>,
    numbers: HashMap<String, usize>,
    extras: Vec<String>,
}

impl List {
    fn label(&self, game: &InstanceSummary) -> String {
        crate::player::display_name(&game.name, self.numbers.get(&game.id).copied())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Browse,
    Import,
    Copy,
    Environment,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Preview {
    Export,
    Copy,
    Playable,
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
    game: InstanceSummary,
    screen: Screen,
    query: Entity<InputState>,
    matching: Vec<usize>,
    scroll: UniformListScrollHandle,
    outer_scroll: ScrollHandle,
    show_extras: bool,
    targets: Picker,
    _subs: Vec<Subscription>,
    folder_name: Entity<InputState>,
    game_name: Entity<InputState>,
    incoming_name: Entity<InputState>,
    playable: bool,
    folder: Option<String>,
    // Retain only a screenful of already visited, decoded thumbnails. No
    // speculative reads of every world on opening a large folder.
    icons: VecDeque<(String, Arc<RenderImage>)>,
    icon_epoch: u64,
    target: String,
    extras: BTreeSet<String>,
    list: Option<List>,
    review: Option<Arc<Pending>>,
    show_locations: bool,
    busy: Option<&'static str>,
    loading_list: bool,
    refresh_pending: bool,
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
        "此存档没有记录游玩时间和版本".into()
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
        Self::build(parent, false, w, cx)
    }
    pub(super) fn environment(parent: &Manage, w: &mut Window, cx: &mut App) {
        let form = cx.new(|cx| Self::build(parent, true, w, cx));
        w.open_dialog(cx, move |dialog, w, cx| {
            let idle = form.read(cx).busy.is_none();
            dialog
                .title("复制游戏环境")
                .centered()
                .w(px(760.))
                .keyboard(idle)
                .overlay_closable(false)
                .close_button(idle)
                .child(
                    div()
                        .id("copy-game-scroll")
                        .max_h(w.viewport_size().height * 0.69)
                        .overflow_y_scroll()
                        .child(form.clone()),
                )
        })
    }
    fn build(parent: &Manage, env_only: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("查找世界或文件夹"));
        let targets = picker::new(w, cx);
        let id = parent.row.instance.id.clone();
        let subs = vec![
            cx.subscribe(&query, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.filter(cx);
                    cx.notify()
                }
            }),
            cx.subscribe(&targets, |s: &mut Self, _, e: &Confirm, cx| {
                if s.busy.is_none()
                    && s.review.is_none()
                    && matches!(s.screen, Screen::Copy | Screen::Environment)
                    && s.list
                        .as_ref()
                        .is_some_and(|l| l.targets.iter().any(|t| t.id == e.0))
                {
                    if s.target != e.0 {
                        s.target = e.0.clone();
                        s.extras.clear();
                    }
                    s.clear(cx)
                }
            }),
        ];
        cx.on_release(|panel: &mut Panel, cx| {
            panel.forget_images(cx);
        })
        .detach();
        let mut s = Self {
            id: id.clone(),
            target: id,
            service: parent.service.clone(),
            owner: parent.owner.clone(),
            files: parent.files.clone(),
            dir: parent.data.clone(),
            game: parent.row.instance.clone(),
            screen: if env_only {
                Screen::Environment
            } else {
                Screen::Browse
            },
            query,
            matching: Vec::new(),
            scroll: Default::default(),
            outer_scroll: parent.scroll.clone(),
            show_extras: false,
            targets,
            _subs: subs,
            folder_name: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名")),
            game_name: cx.new(|cx| InputState::new(w, cx).placeholder("留空自动命名")),
            incoming_name: cx.new(|cx| InputState::new(w, cx).placeholder("导入的世界")),
            playable: false,
            folder: None,
            icons: VecDeque::new(),
            icon_epoch: 0,
            extras: BTreeSet::new(),
            list: None,
            busy: None,
            loading_list: false,
            refresh_pending: false,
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
    fn reset_scroll(&self) {
        if self.screen != Screen::Environment {
            self.outer_scroll.set_offset(point(px(0.), px(0.)));
        }
    }
    fn current(&self) -> Option<&World> {
        let folder = self.folder.as_ref()?;
        self.list
            .as_ref()?
            .worlds
            .iter()
            .find(|w| w.folder == *folder)
    }
    fn visible_world(&self) -> Option<&World> {
        let l = self.list.as_ref()?;
        let folder = self.folder.as_ref()?;
        self.matching
            .iter()
            .map(|i| &l.worlds[*i])
            .find(|w| &w.folder == folder)
    }
    fn new_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.folder = Some(folder);
        if let Some(window) = self.owner.upgrade().map(|d| d.read(cx).window) {
            let _ = window.update(cx, |_, w, cx| {
                for field in [
                    &self.query,
                    &self.game_name,
                    &self.folder_name,
                    &self.incoming_name,
                ] {
                    if !field.read(cx).value().is_empty() {
                        field.update(cx, |q, cx| q.set_value("", w, cx));
                    }
                }
            });
        }
    }
    fn filter(&mut self, cx: &App) {
        self.matching.clear();
        if let Some(list) = &self.list {
            let q = self.query.read(cx).value().trim().to_lowercase();
            self.matching.extend(
                list.worlds
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| {
                        q.is_empty()
                            || w.folder.to_lowercase().contains(&q)
                            || world_title(w).to_lowercase().contains(&q)
                    })
                    .map(|(i, _)| i),
            );
        }
        self.scroll = UniformListScrollHandle::default();
    }
    fn select(&mut self, key: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some()
            || self.review.is_some()
            || self.screen != Screen::Browse
            || self.folder.as_ref() == Some(&key)
        {
            return;
        }
        if !self
            .list
            .as_ref()
            .is_some_and(|l| l.worlds.iter().any(|world| world.folder == key))
        {
            return;
        }
        self.folder = Some(key);
        self.folder_name.update(cx, |s, cx| s.set_value("", w, cx));
        self.game_name.update(cx, |s, cx| s.set_value("", w, cx));
        self.extras.clear();
        self.clear(cx);
        self.update_icon(cx);
    }
    fn show(&mut self, screen: Screen, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.review.is_some() || self.screen == Screen::Environment {
            return;
        }
        self.screen = screen;
        self.reset_scroll();
        self.clear(cx);
        self.extras.clear();
        self.show_extras = false;
        self.playable = false;
        self.target.clone_from(&self.id);
        if screen == Screen::Copy {
            self.load(cx);
        }
    }
    pub(super) fn refresh_after_game(&mut self, cx: &mut Context<Self>) {
        // No polling. Only the mounted instance can receive the session event.
        if self.screen != Screen::Browse || self.review.is_some() || self.incoming.is_some() {
            return;
        }
        if self.loading_list {
            // If a read was already in flight, its snapshot might predate the exit.
            // Coalesce with exactly one final refresh.
            self.refresh_pending = true;
        } else if self.busy.is_none() {
            self.load(cx);
        }
    }
    pub(super) fn recovered(&mut self, folder: String, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.review.is_some() || self.screen != Screen::Browse {
            return;
        }
        self.new_folder(folder, cx);
        self.clear(cx);
        self.reset_scroll();
        self.load(cx);
    }
    fn forget_images(&mut self, cx: &mut App) {
        for (_, old) in self.icons.drain(..) {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
    }
    fn icon_for(&self, folder: &str) -> Option<&Arc<RenderImage>> {
        self.icons
            .iter()
            .find(|(key, _)| key == folder)
            .map(|(_, image)| image)
    }
    fn selected_icon(&self) -> Option<&Arc<RenderImage>> {
        self.icon_for(self.folder.as_deref()?)
    }
    fn landmark(&self) -> usize {
        let Some(l) = self.list.as_ref() else {
            return 0;
        };
        l.worlds
            .iter()
            .position(|w| self.folder.as_ref() == Some(&w.folder))
            .and_then(|index| l.landmarks.get(index))
            .copied()
            .unwrap_or(0)
    }
    fn update_icon(&mut self, cx: &mut Context<Self>) {
        self.icon_epoch += 1;
        let epoch = self.icon_epoch;
        let Some(folder) = self.current().map(|w| w.folder.clone()) else {
            return;
        };
        if self.icon_for(&folder).is_some() {
            return;
        }
        let key = folder.clone();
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
                        const LIMIT: usize = 8;
                        if s.icons.len() >= LIMIT
                            && let Some((_, old)) = s.icons.pop_front()
                        {
                            cx.defer(move |cx| cx.drop_image(old, None));
                        }
                        s.icons.push_back((key, icon));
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
                let listing = std::mem::take(&mut s.loading_list);
                if listing
                    && std::mem::take(&mut s.refresh_pending)
                    && s.screen == Screen::Browse
                    && s.incoming.is_none()
                {
                    s.load(cx);
                    return;
                }
                match result {
                    Err(e) => {
                        s.incoming = None;
                        if listing {
                            if s.screen == Screen::Copy {
                                // Options could not be loaded. Do not offer stale targets.
                                s.screen = Screen::Browse;
                            } else {
                                s.list = None;
                                s.matching.clear();
                                s.forget_images(cx);
                                s.update_icon(cx);
                            }
                        }
                        s.error = Some(e)
                    }
                    Ok(Done::List(mut l)) => {
                        if s.screen == Screen::Copy
                            && let Some(source) = &mut s.list
                        {
                            l.worlds = std::mem::take(&mut source.worlds);
                            l.landmarks = std::mem::take(&mut source.landmarks);
                        }
                        if s.folder.is_none() && s.screen == Screen::Browse {
                            s.folder = l.worlds.first().map(|w| w.folder.clone());
                        }
                        // Keep missing choices unmatched. Never turn a vanished world
                        // into an environment-only copy or silently retarget a write.
                        s.extras.retain(|n| l.extras.contains(n));
                        s.list = Some(l);
                        s.filter(cx);
                        if s.screen == Screen::Browse {
                            s.forget_images(cx);
                            s.update_icon(cx);
                        }
                        if let Some(list) = &s.list
                            && let Some(pos) = s
                                .matching
                                .iter()
                                .position(|i| Some(&list.worlds[*i].folder) == s.folder.as_ref())
                        {
                            s.scroll.scroll_to_item(pos, ScrollStrategy::Center);
                        }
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
                        s.reset_scroll();
                        s.review = Some(plan);
                        s.result = None
                    }
                    Ok(Done::Written(r)) => {
                        s.review = None;
                        if r.instance_id == s.id
                            && !r.created
                            && let Some(folder) = r.path.file_name().and_then(|p| p.to_str())
                        {
                            s.new_folder(folder.to_owned(), cx)
                        }
                        if s.screen != Screen::Environment {
                            s.screen = Screen::Browse
                        }
                        s.extras.clear();
                        s.reset_scroll();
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
        if self.busy.is_some() {
            return;
        }
        self.loading_list = true;
        let id = self.id.clone();
        let svc = self.service.clone();
        let screen = self.screen;
        let need_targets =
            matches!(screen, Screen::Copy | Screen::Environment) && self.result.is_none();
        let created = self
            .result
            .as_ref()
            .filter(|r| r.created)
            .map(|r| r.instance_id.clone());
        let source = self.game.clone();
        let task = self.files.run(move || {
            // Copy options need destinations, not another pass over every level.dat.
            // The selected files are checked again during preview and at commit.
            let (worlds, shared) = if matches!(screen, Screen::Environment | Screen::Copy) {
                (
                    Vec::new(),
                    svc.instance_directories(&id)?.shared_writable_dir,
                )
            } else {
                svc.world_listing(&id)?
            };
            let extras = if need_targets && !shared {
                svc.world_extras(&id)?
            } else {
                vec![]
            };
            let games = if need_targets {
                svc.list_instances()?.instances
            } else if let Some(new_id) = created {
                vec![source, svc.instance(&new_id)?]
            } else {
                vec![source]
            };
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
            let landmarks = crate::art::landmarks(worlds.iter().map(|w| w.folder.as_str()));
            Ok::<_, ylmcl_contract::CommandError>(Done::List(List {
                shared,
                worlds,
                landmarks,
                targets,
                numbers,
                extras,
            }))
        });
        self.run(
            if need_targets {
                "正在读取可选游戏和个人资料…"
            } else {
                "正在读取存档…"
            },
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
        if self.review.is_some()
            || self.incoming.is_some()
            || self.screen == Screen::Copy
            || self.screen == Screen::Environment
        {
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
    fn preview(&mut self, mode: Preview, cx: &mut Context<Self>) {
        if self.review.is_some() || self.busy.is_some() {
            return;
        }
        if self.screen == Screen::Environment {
            if self.folder.is_some() || mode != Preview::Playable {
                return;
            }
        } else if self.current().is_none() {
            self.error = Some("这个存档已找不到，请刷新后重新选择。".into());
            cx.notify();
            return;
        }
        let folder = self.folder.clone();
        let target = self.target.clone();
        let id = self.id.clone();
        let extras = self.extras.clone();
        let svc = self.service.clone();
        let label = folder.as_deref().unwrap_or(&self.game.name);
        let name = Self::name(
            if mode == Preview::Playable {
                &self.game_name
            } else {
                &self.folder_name
            },
            if mode == Preview::Playable {
                format!("{} · 独立副本", label)
            } else {
                format!("{} - 副本", label)
            },
            cx,
        );
        let task = self.files.run(move || {
            if mode == Preview::Export {
                return svc
                    .review_world_export(&id, folder.as_deref().unwrap_or_default())
                    .map(Pending::Export);
            }
            let dest = if mode == Preview::Playable {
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
        if self.busy.is_some() {
            return;
        }
        let Some(plan) = self.review.clone() else {
            return;
        };
        let svc = self.service.clone();
        let files = self.files.clone();
        let accept = self.accepted;
        if !accept
            && match plan.as_ref() {
                Pending::Import(_) => true,
                Pending::Copy(p) => p.cross_instance(),
                Pending::Export(_) => false,
            }
        {
            return;
        }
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
