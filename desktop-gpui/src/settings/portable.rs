//! Settings maintenance: file selection → read-only comparison → explicit apply.
use super::{muted, section, title};
use crate::{
    file_work::FileWork,
    preferences::{self, BIOMES, ColorMode, LaunchWindow, Preferences, backup},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
    },
    *,
};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::AppService;
use ylmcl_contract::{GameWindow, LaunchDefaults, MemorySetting, SourcePreference};

#[derive(Clone)]
pub(super) struct Workbench {
    pub layout: Entity<crate::home_layout::Panel>,
    pub scene: Entity<crate::home_scene::HomeScene>,
    pub chrome: Entity<crate::player_chrome::Panel>,
    pub music: Entity<crate::music::Music>,
    pub notices: Entity<crate::notices::Panel>,
}

impl Workbench {
    fn busy(&self, group: backup::Group, cx: &App) -> bool {
        match group {
            backup::Group::Layout => self.layout.read(cx).backup_busy(),
            backup::Group::Scene => !self.scene.read(cx).can_migrate(),
            backup::Group::Chrome => self.chrome.read(cx).backup_busy(),
            backup::Group::Music => !self.music.read(cx).can_migrate(),
            backup::Group::Notices => self.notices.read(cx).backup_busy(),
        }
    }

    fn reload(&self, group: backup::Group, cx: &mut App) {
        match group {
            backup::Group::Layout => self.layout.update(cx, |p, cx| p.reload_after_backup(cx)),
            backup::Group::Scene => self.scene.update(cx, |p, cx| p.reload_after_backup(cx)),
            backup::Group::Chrome => self.chrome.update(cx, |p, cx| p.reload_after_backup(cx)),
            backup::Group::Music => self.music.update(cx, |p, cx| p.reload_after_backup(cx)),
            backup::Group::Notices => self.notices.update(cx, |p, cx| p.reload_after_backup(cx)),
        }
    }
}

pub(super) struct Applied;
impl EventEmitter<Applied> for Panel {}

pub(super) struct Panel {
    svc: Arc<AppService>,
    files: FileWork,
    prefs: Entity<preferences::Panel>,
    workbench: Workbench,
    data: PathBuf,
    plan: Option<backup::Plan>,
    work: Option<&'static str>,
    result: Option<Result<&'static str, String>>,
    for_reset: bool,
}

struct Preview {
    owner: WeakEntity<Panel>,
    _updates: Subscription,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner
            .upgrade()
            .map_or_else(div, |owner| owner.read(cx).preview(self.owner.clone(), cx))
    }
}

impl Panel {
    pub(super) fn new(
        svc: Arc<AppService>,
        files: FileWork,
        prefs: Entity<preferences::Panel>,
        workbench: Workbench,
        data: PathBuf,
    ) -> Self {
        Self {
            svc,
            files,
            prefs,
            workbench,
            data,
            plan: None,
            work: None,
            result: None,
            for_reset: false,
        }
    }

    pub(super) fn receive(
        &mut self,
        path: std::path::PathBuf,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.work.is_some() || self.plan.is_some() {
            return false;
        }
        self.read_preview(backup::Target::File(path), true, w, cx);
        true
    }

    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.plan = None;
        self.for_reset = false;
        self.work = Some("正在选择设置文件");
        self.result = None;
        let window = w.window_handle();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 YLMCL 设置备份".into()),
        });
        cx.spawn(async move |view, cx| {
            let selection = picker
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
                .map(|paths| paths.and_then(|p| p.into_iter().next()));
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| match selection {
                    Ok(Some(path)) => s.read_preview(backup::Target::File(path), true, w, cx),
                    Ok(None) => {
                        s.work = None;
                        cx.notify();
                    }
                    Err(e) => {
                        s.work = None;
                        s.result = Some(Err(e));
                        cx.notify();
                    }
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn read_preview(
        &mut self,
        target: backup::Target,
        open: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let reset = target.reset_group();
        self.for_reset = reset.is_some();
        self.work = Some(if reset.is_some() {
            "正在读取本组设置"
        } else {
            "正在读取设置预览"
        });
        self.result = None;
        let svc = self.svc.clone();
        let data = self.data.clone();
        let window = w.window_handle();
        let task = self
            .files
            .run(move || backup::preview_target(&svc, &data, target));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let ready = result.is_ok();
            let _ = window.update(cx, |_, w, cx| {
                if view
                    .update(cx, |s, cx| {
                        s.work = None;
                        match result {
                            Ok(plan) => s.plan = Some(plan),
                            Err(e) => s.result = Some(Err(e)),
                        }
                        cx.notify();
                    })
                    .is_ok()
                    && ready
                    && open
                    && !w.has_active_dialog(cx)
                    && let Some(view) = view.upgrade()
                {
                    let preview = cx.new(|cx| Preview {
                        owner: view.downgrade(),
                        _updates: cx.observe(&view, |_, _, cx| cx.notify()),
                    });
                    w.open_dialog(cx, move |d, w, cx| {
                        let s = view.read(cx);
                        let idle = s.work.is_none();
                        d.centered()
                            .w((w.viewport_size().width - px(36.)).min(px(620.)))
                            .max_h((w.viewport_size().height - px(36.)).min(px(660.)))
                            .title(reset.map_or_else(
                                || "预览设置迁移".to_owned(),
                                |g| format!("恢复「{}」", g.label()),
                            ))
                            .entrance(DialogEntrance::FadeSlide)
                            .keyboard(idle)
                            .overlay_closable(idle)
                            .close_button(idle)
                            .child(preview.clone())
                    });
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.for_reset = false;
        self.work = Some("正在选择导出位置");
        self.result = None;
        let picker = cx.prompt_for_new_path(&self.data, Some("ylmcl-preferences.json"));
        let data = self.data.clone();
        let svc = self.svc.clone();
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let result = match picker
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            {
                Ok(Some(path)) => {
                    let _ = view.update(cx, |s, cx| {
                        s.work = Some("正在导出设置");
                        cx.notify();
                    });
                    files
                        .run(move || backup::export(&svc, &data, &path))
                        .await
                        .and_then(|r| r)
                        .map(|()| Some("设置已导出。"))
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                s.result = result.transpose();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.work.is_some() || self.prefs.read(cx).busy {
            return;
        }
        let Some(plan) = self.plan.clone().filter(|p| self.has_changes(p, cx)) else {
            return;
        };
        let reset = plan.source.reset_group();
        let groups: Vec<_> = plan.groups().collect();
        if reset == Some(backup::ResetGroup::MusicWindowNav)
            && self.workbench.busy(backup::Group::Music, cx)
        {
            self.result = Some(Err("背景音乐正在读取或保存，请稍候再恢复。".into()));
            cx.notify();
            return;
        }
        if let Some(group) = groups.iter().copied().find(|g| self.workbench.busy(*g, cx)) {
            self.result = Some(Err(format!(
                "{}正在保存或读取，请稍候再应用。",
                group.label()
            )));
            cx.notify();
            return;
        }
        self.work = Some(if reset.is_some() {
            "正在恢复本组默认"
        } else {
            "正在应用偏好"
        });
        self.result = None;
        cx.refresh_windows();
        let svc = self.svc.clone();
        let data = self.data.clone();
        let window = w.window_handle();
        let task = self.files.run(move || plan.apply(&svc, &data));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let applied = result.is_ok();
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                match result {
                    Ok(prefs) => {
                        if reset == Some(backup::ResetGroup::MusicWindowNav) {
                            s.workbench
                                .music
                                .update(cx, |p, cx| p.pause_after_preferences_reset(cx));
                        }
                        s.prefs.update(cx, |p, cx| p.accept_backup(prefs, cx));
                        for group in groups {
                            s.workbench.reload(group, cx);
                        }
                        s.plan = None;
                        s.result = Some(Ok(if reset.is_some() {
                            "本组已恢复默认。现有实例、世界和素材未删除。"
                        } else {
                            "偏好已应用。账号、实例与启动命令未更改。"
                        }));
                        cx.emit(Applied);
                    }
                    Err(e) => s.result = Some(Err(e)),
                }
                cx.refresh_windows();
                cx.notify();
            });
            if applied {
                let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
            }
        })
        .detach();
        cx.notify();
    }

    fn has_changes(&self, plan: &backup::Plan, cx: &App) -> bool {
        plan.changed()
            || (plan.source.reset_group() == Some(backup::ResetGroup::MusicWindowNav)
                && self.workbench.music.read(cx).wants_playback())
    }

    fn feedback(&self, cx: &App) -> Option<Stateful<Div>> {
        if let Some(work) = self.work {
            return Some(muted(work, cx).id("backup-progress").role(Role::Status));
        }
        self.result.as_ref().map(|result| match result {
            Ok(msg) => muted(*msg, cx).id("backup-result").role(Role::Status),
            Err(e) => div()
                .id("backup-error")
                .role(Role::Alert)
                .text_sm()
                .text_color(cx.theme().danger)
                .child(e.clone()),
        })
    }

    fn preview(&self, owner: WeakEntity<Self>, cx: &App) -> Div {
        let Some(plan) = self.plan.as_ref() else {
            return div();
        };
        let busy = self.work.is_some();
        let retry = owner.clone();
        let target = plan.source.clone();
        let reset = target.reset_group();
        let source = match &target {
            backup::Target::File(path) => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            backup::Target::Defaults(group) => group.scope().to_owned(),
        };
        let has_changes = self.has_changes(plan, cx);
        let mut extra = Vec::new();
        if plan.old_game.isolation != plan.game.isolation {
            let label = |v| match v {
                ylmcl_contract::IsolationPolicy::Off => "使用游戏根目录",
                ylmcl_contract::IsolationPolicy::All => "所有版本分开",
                ylmcl_contract::IsolationPolicy::ModCapable => "仅可安装模组的版本分开",
                ylmcl_contract::IsolationPolicy::NonRelease => "仅非正式版分开",
                ylmcl_contract::IsolationPolicy::ModCapableOrNonRelease => {
                    "可安装模组的版本与非正式版分开"
                }
            };
            extra.push((
                "默认游戏隔离",
                label(plan.old_game.isolation).to_owned(),
                label(plan.game.isolation).to_owned(),
            ));
        }
        if plan.old_shell.sources != plan.shell.sources {
            extra.push((
                "分类下载源",
                String::new(),
                "应用备份中的分项选择".to_owned(),
            ));
        }
        if plan.old_game.jvm_policy.unwrap_or_default().priority
            != plan.game.jvm_policy.unwrap_or_default().priority
        {
            let describe = |p: ylmcl_contract::JvmPolicy| {
                format!(
                    "优先级{}",
                    match p.priority {
                        ylmcl_contract::ProcessPriority::Normal => "正常",
                        ylmcl_contract::ProcessPriority::BelowNormal => "低于正常",
                        ylmcl_contract::ProcessPriority::AboveNormal => "高于正常",
                    }
                )
            };
            extra.push((
                "游戏进程",
                describe(plan.old_game.jvm_policy.unwrap_or_default()),
                describe(plan.game.jvm_policy.unwrap_or_default()),
            ));
        }
        if let Some(old) = plan.launch_reset() {
            let default = LaunchDefaults::default();
            for (changed, label, value) in [
                (
                    old.java != default.java,
                    "Java",
                    "手动或指定来源 → 自动匹配".to_owned(),
                ),
                (
                    old.jvm_arguments != default.jvm_arguments,
                    "JVM 参数",
                    arguments(old.jvm_arguments.as_ref().map(Vec::len)),
                ),
                (
                    old.game_arguments != default.game_arguments,
                    "游戏参数",
                    arguments(old.game_arguments.as_ref().map(Vec::len)),
                ),
                (
                    old.pre_launch_command != default.pre_launch_command,
                    "启动前命令",
                    "已设置 → 移除全局命令".into(),
                ),
                (
                    old.pre_launch_wait != default.pre_launch_wait,
                    "启动等待规则",
                    "自定义 → 默认".into(),
                ),
            ] {
                if changed {
                    extra.push((label, String::new(), value));
                }
            }
        }
        if reset == Some(backup::ResetGroup::MusicWindowNav)
            && self.workbench.music.read(cx).wants_playback()
        {
            extra.push(("当前播放", "已请求播放".into(), "暂停".into()));
        }
        let mut rows = div().flex().flex_col().gap_2();
        for (label, before, after) in [
            ("外观", appearance(plan.old_shell), appearance(plan.shell)),
            (
                "游戏打开后",
                launcher(plan.old_shell.launch_window).into(),
                launcher(plan.shell.launch_window).into(),
            ),
            (
                "启动器资源使用",
                plan.old_shell.resources.label().into(),
                plan.shell.resources.label().into(),
            ),
            (
                "默认内存",
                memory(plan.old_game.memory),
                memory(plan.game.memory),
            ),
            (
                "游戏窗口",
                game_window(plan.old_game.window),
                game_window(plan.game.window),
            ),
            (
                "下载来源",
                source_name(plan.old_game.transfers.sources.file_downloads).into(),
                source_name(plan.game.transfers.sources.file_downloads).into(),
            ),
        ]
        .into_iter()
        .chain(plan.workbench_comparisons())
        .chain(extra)
        .filter(|(_, a, b)| reset.is_none() || a != b)
        {
            let value = if before.is_empty() || before == after {
                after
            } else {
                format!("{before} → {after}")
            };
            rows = rows.child(
                div()
                    .flex()
                    .gap_3()
                    .items_start()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .child(muted(label, cx).w_24().flex_shrink_0())
                    .child(div().min_w_0().flex_1().child(value)),
            );
        }
        let additional = [
            (
                plan.old_shell.catalog != plan.shell.catalog
                    || plan.old_shell.naming != plan.shell.naming
                    || plan.old_shell.mod_file_first != plan.shell.mod_file_first,
                "社区资源偏好",
            ),
            (
                plan.old_game.transfers != plan.game.transfers,
                "下载、版本列表与目录",
            ),
            (
                plan.old_game.gc != plan.game.gc
                    || plan.old_game.window_title != plan.game.window_title,
                "默认窗口标题与 GC",
            ),
        ]
        .into_iter()
        .filter_map(|(changed, label)| changed.then_some(label))
        .collect::<Vec<_>>();
        div().flex().flex_col().min_h_0().gap_3()
            .child(div().id("portable-preview-body").min_h_0().overflow_y_scroll()
                .flex().flex_col().gap_3()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(source))
                .child(rows)
                .children((!additional.is_empty()).then(|| muted(format!("同时更新：{}。", additional.join("、")), cx)))
                .children(plan.notes.iter().map(|note| muted(*note, cx)))
                .child(muted(if !has_changes && reset.is_some() {
                    "这组已是默认值，无需更改。"
                } else if reset.is_some() {
                    "只恢复这一组；不会删除实例、世界、图片或音乐。"
                } else if has_changes {
                    "仅应用启动器偏好，不移动实例，也不会载入账号、密钥、订阅地址或启动命令。"
                } else {
                    "可应用的偏好与本机相同。"
                }, cx))
                .children(self.feedback(cx)))
            .child(div().flex_shrink_0().flex().flex_wrap().justify_end().gap_2()
                .children(self.result.as_ref().is_some_and(Result::is_err).then(|| {
                    Button::new("backup-review-again").ghost().label("重新预览").disabled(busy)
                        .on_click(move |_, w, cx| {
                            let _ = retry.update(cx, |s, cx| s.read_preview(target.clone(), false, w, cx));
                        })
                }))
                .child(Button::new("backup-cancel").outline().label("取消").disabled(busy)
                    .on_click(|_, w, cx| w.close_dialog(cx)))
                .child(Button::new("backup-apply").primary()
                    .label(if reset.is_some() { "恢复本组默认" } else { "应用这份偏好" })
                    .disabled(busy || !has_changes || self.prefs.read(cx).busy)
                    .on_click(move |_, w, cx| { let _ = owner.update(cx, |s, cx| s.apply(w, cx)); })))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.work.is_some();
        let backup = section(cx)
            .child(title("迁移设置"))
            .child(muted(
                "换机时若要保留背景和音乐，请先导入媒体，再导入设置。设置文件只包含偏好，游戏和世界备份需单独迁出，账号需重新登录。",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("backup-preview")
                            .outline()
                            .label("导入并预览…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| s.choose(w, cx))),
                    )
                    .child(
                        Button::new("backup-export")
                            .outline()
                            .label("导出设置…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.export(cx))),
                    ),
            )
            .children((!self.for_reset).then(|| self.feedback(cx)).flatten());
        div().flex().flex_col().gap_3().child(backup).child(
            section(cx)
                .child(title("分组恢复默认"))
                .child(muted(
                    "选一组查看会还原哪些设置，不删除实例、世界或素材。",
                    cx,
                ))
                .child(div().flex().flex_wrap().gap_2().children(
                    backup::ResetGroup::ALL.into_iter().map(|group| {
                        Button::new(group.id())
                            .outline()
                            .label(group.label())
                            .tooltip(group.scope())
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.work.is_none() {
                                    s.plan = None;
                                    s.read_preview(backup::Target::Defaults(group), true, w, cx);
                                }
                            }))
                    }),
                ))
                .children(self.for_reset.then(|| self.feedback(cx)).flatten()),
        )
    }
}

fn arguments(count: Option<usize>) -> String {
    count.map_or_else(|| "默认".into(), |n| format!("自定义（{n} 项） → 默认"))
}

fn appearance(p: Preferences) -> String {
    let theme = match p.color {
        ColorMode::Dark => "深色",
        ColorMode::Light => "浅色",
        ColorMode::System => "跟随系统",
    };
    let biome = BIOMES[p.biome as usize].1;
    format!(
        "{theme} · {biome} · {} · 特效{}{}",
        if p.classic_valley {
            "松林夕照"
        } else {
            "晨曦瞭望塔"
        },
        p.effects.label(),
        if p.reduce_motion {
            " · 减少动效"
        } else {
            ""
        }
    )
}

fn launcher(value: LaunchWindow) -> &'static str {
    match value {
        LaunchWindow::KeepOpen => "保留启动器",
        LaunchWindow::ExitWhenReady => "关闭启动器",
        LaunchWindow::RestoreAfterGame => "游戏结束后恢复启动器",
    }
}

fn memory(value: Option<MemorySetting>) -> String {
    match value {
        Some(MemorySetting::Fixed { megabytes }) => format!("{megabytes} MiB"),
        Some(MemorySetting::Auto) => "自动分配".into(),
        _ => "默认分配".into(),
    }
}

fn game_window(value: GameWindow) -> String {
    match value {
        GameWindow::Sized { width, height } => format!("{width} × {height}"),
        GameWindow::LauncherSize => "跟随启动器尺寸".into(),
        GameWindow::Fullscreen => "全屏".into(),
        GameWindow::Maximized => "最大化".into(),
        GameWindow::Default => "默认窗口".into(),
    }
}

fn source_name(value: SourcePreference) -> &'static str {
    match value {
        SourcePreference::OfficialFirst => "官方优先",
        SourcePreference::MirrorFirst => "镜像优先",
        SourcePreference::OfficialOnly => "仅官方",
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Panel, Workbench};
    use crate::{file_work::FileWork, preferences};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use serde_json::json;
    use std::{fs, sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    use ylmcl_contract::GameWindow;

    #[gpui_kit::test]
    async fn backup_and_group_reset_dialogs_preview_cancel_and_apply(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("portable.json");
        let data = dir.path().join("profile");
        let svc = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(data.clone()),
                ..Default::default()
            })
            .unwrap(),
        );
        let mut backup = svc.portable_settings().unwrap();
        backup.window = GameWindow::Fullscreen;
        fs::write(
            &source,
            serde_json::to_vec(&json!({
                "format": "ylmcl-preferences/1",
                "appearance": {"theme": "light", "biome": "cherry", "reduceMotion": true},
                "windowPolicy": "keep_open",
                "workspace": {
                    "layout": {"library": false, "resources": true, "order": "resources", "note": "新首页留言"},
                    "title": "归档工作台", "hidden": ["java"], "titleAlign": "center",
                    "releases": true, "announcements": "important", "volume": 18,
                    "feed": "https://external.invalid/should-not-import",
                },
                "game": backup,
            }))
            .unwrap(),
        )
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (prefs, snapshot) = preferences::Panel::load(data.clone(), rt.handle().clone());
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(snapshot);
            cx.set_reduce_motion(true);
        });
        let window = cx.open_window(size(px(900.), px(750.)), |w, cx| {
            let prefs = cx.new(|_| prefs);
            let files = FileWork::Headless(cx.background_executor().clone());
            let handle = rt.handle().clone();
            let scene = cx.new(|_| crate::home_scene::HomeScene::new(data.clone(), files.clone()));
            let workbench = Workbench {
                layout: cx.new(|_| {
                    crate::home_layout::Panel::new(
                        data.clone(),
                        files.clone(),
                        svc.clone(),
                        handle.clone(),
                    )
                }),
                chrome: cx.new(|cx| {
                    crate::player_chrome::Panel::new(data.clone(), files.clone(), scene.clone(), cx)
                }),
                music: cx
                    .new(|_| crate::music::Music::new(data.clone(), svc.clone(), files.clone())),
                notices: cx.new(|_| {
                    crate::notices::Panel::new(data.clone(), svc.clone(), handle, files.clone())
                }),
                scene,
            };
            let panel = cx.new(|_| Panel::new(svc.clone(), files, prefs, workbench, data.clone()));
            Root::new(panel, w, cx)
        });
        let limit = Duration::from_secs(4);
        for button in ["backup-cancel", "backup-apply"] {
            cx.update_window(window.into(), |_, w, cx| w.click("backup-preview", cx))
                .unwrap();
            cx.simulate_path_prompt_response(|_| Some(vec![source.clone()]));
            cx.wait_for(window.into(), limit, |w, _| w.try_find(button).is_some())
                .await;
            assert_eq!(svc.launch_defaults().unwrap().window, GameWindow::Default);
            assert!(!data.join("native-desktop/home-layout.json").exists());
            cx.update_window(window.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                w.click(button, cx);
            })
            .unwrap();
            cx.wait_for(window.into(), limit, |w, _| w.try_find(button).is_none())
                .await;
        }
        assert_eq!(
            svc.launch_defaults().unwrap().window,
            GameWindow::Fullscreen
        );
        let layout = crate::home_layout::store::load(&data).unwrap();
        assert_eq!(layout.layout.note(), Some("新首页留言"));
        let chrome = crate::player_chrome::store::load(&data).unwrap();
        assert_eq!(chrome.title, "归档工作台");
        assert!(chrome.hidden.contains(&crate::player_chrome::Nav::Java));
        let notices = crate::notices::store::load(&data).unwrap();
        assert!(notices.releases && notices.feed.is_empty());
        assert_eq!(
            crate::music::storage::read(&data).unwrap().options.volume,
            18
        );
        cx.update(|cx| {
            assert_eq!(
                cx.global::<preferences::Preferences>().color,
                preferences::ColorMode::Light
            );
        });
        for button in ["backup-cancel", "backup-apply"] {
            cx.update_window(window.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                w.click("reset-appearance", cx);
            })
            .unwrap();
            cx.wait_for(window.into(), limit, |w, _| w.try_find(button).is_some())
                .await;
            assert_eq!(
                crate::home_layout::store::load(&data)
                    .unwrap()
                    .layout
                    .note(),
                Some("新首页留言")
            );
            cx.update_window(window.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                w.click(button, cx);
            })
            .unwrap();
            cx.wait_for(window.into(), limit, |w, _| w.try_find(button).is_none())
                .await;
        }
        assert!(
            crate::home_layout::store::load(&data)
                .unwrap()
                .layout
                .note()
                .is_none()
        );
        assert_eq!(crate::player_chrome::store::load(&data).unwrap(), chrome);
        assert_eq!(crate::notices::store::load(&data).unwrap(), notices);
        assert_eq!(
            crate::music::storage::read(&data).unwrap().options.volume,
            18
        );
        assert_eq!(
            svc.launch_defaults().unwrap().window,
            GameWindow::Fullscreen
        );
        cx.update(|cx| {
            assert_eq!(
                cx.global::<preferences::Preferences>().color,
                preferences::ColorMode::Dark
            )
        });
    }
}
