//! Portable, shell-owned window behavior. Minecraft settings and instance
//! documents remain owned by AppService. Never replace a malformed file.
pub(crate) mod backup;
use gpui_kit::{
    component::{ActiveTheme, radio::RadioGroup},
    *,
};
use serde::{Deserialize, Serialize};
use crate::resource_policy::Mode;
use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;
use ylmcl_storage::{FileLease, write_atomic_blocking};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Dark,
    Light,
    System,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum Biome {
    #[default]
    Forest,
    Cherry,
    Desert,
    Snow,
    Nether,
    End,
}
pub const BIOMES: [(Biome, &str); 6] = [
    (Biome::Forest, "森林"),
    (Biome::Cherry, "樱花林"),
    (Biome::Desert, "沙漠"),
    (Biome::Snow, "雪原"),
    (Biome::Nether, "下界"),
    (Biome::End, "末地"),
];
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LaunchWindow {
    #[default]
    #[serde(alias = "minimize_when_ready")]
    KeepOpen,
    ExitWhenReady,
    #[serde(alias = "close_when_ready")]
    RestoreAfterGame,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CatalogSource {
    #[default]
    All,
    Modrinth,
    CurseForge,
}
impl CatalogSource {
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Modrinth => "modrinth-v2",
            Self::CurseForge => "curseforge-v1",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Naming {
    #[default]
    Original,
    Prefix,
    Suffix,
}
impl Naming {
    pub fn label(self, title: &str) -> Option<ylmcl_contract::ResourceFileLabel> {
        (self != Self::Original).then(|| ylmcl_contract::ResourceFileLabel {
            title: title.into(),
            suffix: self == Self::Suffix,
        })
    }
}
/// Surface treatment and motion are independent of how long we retain data.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Effects {
    #[default]
    Automatic,
    Simple,
    Rich,
}
impl Effects {
    pub(crate) const ALL: [Self; 3] = [Self::Automatic, Self::Simple, Self::Rich];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Automatic => "跟随资源档位",
            Self::Simple => "轻量",
            Self::Rich => "完整",
        }
    }

    pub(crate) fn rich(self, resources: Mode) -> bool {
        match self {
            Self::Automatic => resources != Mode::Economy,
            Self::Simple => false,
            Self::Rich => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub launch_window: LaunchWindow,
    pub(crate) resources: Mode,
    pub reduce_motion: bool,
    pub(crate) effects: Effects,
    pub(crate) classic_valley: bool,
    pub color: ColorMode,
    pub biome: Biome,
    pub catalog: CatalogSource,
    pub naming: Naming,
    pub mod_file_first: bool,
    pub(crate) sources: crate::catalog_selection::Selections,
}
impl Global for Preferences {}
pub(crate) struct PreferenceOwner(pub(crate) Entity<Panel>);
impl Global for PreferenceOwner {}
#[derive(Clone, Copy)]
pub(crate) enum Change {
    Catalog(CatalogSource),
    CatalogProviders(
        crate::catalog_selection::Scope,
        crate::catalog_selection::Choice,
    ),
    Naming(Naming),
    ModFileFirst(bool),
    Theme(ColorMode),
    Biome(Biome),
    Window(LaunchWindow),
    Motion(bool),
    Effects(Effects),
    ClassicValley(bool),
    Resources(Mode),
}
fn read(dir: &Path) -> Result<Preferences, String> {
    match fs::read(dir.join("native-desktop/workspace.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("窗口偏好格式无效：{e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn persist(dir: &Path, change: Change) -> Result<Preferences, String> {
    let _guard = FileLease::acquire_exclusive(&dir.join("native-desktop/workspace.lease"))
        .map_err(|e| e.to_string())?;
    let mut next = read(dir)?;
    match change {
        Change::Catalog(v) => next.catalog = v,
        Change::CatalogProviders(scope, choice) => next.sources.set(scope, choice),
        Change::Naming(v) => next.naming = v,
        Change::ModFileFirst(v) => next.mod_file_first = v,
        Change::Theme(m) => next.color = m,
        Change::Biome(b) => next.biome = b,
        Change::Window(p) => next.launch_window = p,
        Change::Motion(v) => next.reduce_motion = v,
        Change::Effects(v) => next.effects = v,
        Change::ClassicValley(v) => next.classic_valley = v,
        Change::Resources(v) => next.resources = v,
    }
    write_preferences(dir, next)?;
    Ok(next)
}

fn write_preferences(dir: &Path, next: Preferences) -> Result<(), String> {
    write_atomic_blocking(
        dir.join("native-desktop/workspace.json"),
        &serde_json::to_vec(&next).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
// A mouse-directed pose isn't an entrance animation. Keep direct in-window
// manipulation available in the light preset unless the user or OS opted out.
struct DirectMotion(bool);
impl Global for DirectMotion {}
pub(crate) fn follow_pointer(cx:&App)->bool{
    !cx.reduce_motion() || cx.try_global::<DirectMotion>().is_some_and(|m|m.0)
}

pub fn apply_motion(cx: &mut App) {
    #[cfg(windows)]
    let system = ylmcl_desktop_host::pointer::reduced_motion();
    #[cfg(not(windows))]
    let system = false;
    let p = *cx.global::<Preferences>();
    let light=!p.effects.rich(p.resources);
    cx.set_global(DirectMotion(light && !system && !p.reduce_motion));
    cx.set_reduce_motion(system || p.reduce_motion || light);
}
pub struct Panel {
    dir: PathBuf,
    runtime: Handle,
    pub(crate) busy: bool,
    pub(crate) error: Option<String>,
    pending: VecDeque<Change>,
    writing_sources: Option<(
        crate::catalog_selection::Scope,
        crate::catalog_selection::Choice,
    )>,
}
impl Panel {
    pub(crate) fn pending_sources(
        &self,
        scope: crate::catalog_selection::Scope,
    ) -> Option<crate::catalog_selection::Choice> {
        self.pending
            .iter()
            .rev()
            .find_map(|change| match *change {
                Change::CatalogProviders(key, value) if key == scope => Some(value),
                _ => None,
            })
            .or(self
                .writing_sources
                .filter(|(key, _)| *key == scope)
                .map(|(_, value)| value))
    }
    pub(crate) fn accept_backup(&mut self, prefs: Preferences, cx: &mut Context<Self>) {
        self.error = None;
        cx.set_global(prefs);
        apply_motion(cx);
        cx.refresh_windows();
        cx.notify();
    }

    pub fn load(dir: PathBuf, runtime: Handle) -> (Self, Preferences) {
        let (prefs, error) = match read(&dir) {
            Ok(p) => (p, None),
            Err(e) => (
                Preferences {
                    launch_window: LaunchWindow::KeepOpen,
                    reduce_motion: true,
                    ..Default::default()
                },
                Some(e),
            ),
        };
        (
            Self {
                dir,
                runtime,
                busy: false,
                error,
                pending: VecDeque::new(),
                writing_sources: None,
            },
            prefs,
        )
    }
    pub(crate) fn save(&mut self, change: Change, cx: &mut Context<Self>) {
        if self.busy {
            if let Change::CatalogProviders(scope, _) = change
                && let Some(previous) = self.pending.iter_mut().rev().find(|previous| {
                    matches!(previous, Change::CatalogProviders(key, _) if *key == scope)
                }) {
                *previous = change;
                return;
            }
            self.pending.push_back(change);
            return;
        }
        self.busy = true;
        self.writing_sources = match change {
            Change::CatalogProviders(scope, choice) => Some((scope, choice)),
            _ => None,
        };
        cx.notify();
        let dir = self.dir.clone();
        let job = self.runtime.spawn_blocking(move || persist(&dir, change));
        cx.spawn(async move |view, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.writing_sources = None;
                match result {
                    Ok(p) => {
                        cx.set_global(p);
                        apply_motion(cx);
                        s.error = None;
                        cx.refresh_windows()
                    }
                    Err(e) => s.error = Some(e),
                };
                if let Some(next) = s.pending.pop_front() {
                    s.save(next, cx);
                }
                cx.notify()
            });
        })
        .detach()
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = *cx.global::<Preferences>();
        let policies = [
            LaunchWindow::KeepOpen,
            LaunchWindow::ExitWhenReady,
            LaunchWindow::RestoreAfterGame,
        ];
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::section("游戏窗口出现后")),
            )
            .child(
                RadioGroup::horizontal("launch-window-policy")
                    .children([
                        "保留启动器",
                        "关闭启动器",
                        "游戏结束后恢复启动器",
                    ])
                    .selected_index(policies.iter().position(|p| *p == prefs.launch_window))
                    .disabled(self.busy)
                    .on_change(
                        cx.listener(move |s, i, _, cx| s.save(Change::Window(policies[*i]), cx)),
                    ),
            )
            .child(crate::ui::note(match prefs.launch_window {
                LaunchWindow::KeepOpen => "可以随时切回。游戏运行时，启动器会自动让出闲置内存。",
                LaunchWindow::ExitWhenReady => "后台占用最低。启动器退出后不会继续收集游戏输出，也无法记录退出原因。",
                LaunchWindow::RestoreAfterGame => "玩游戏时只留一个小程序记录运行情况。退出游戏后，启动器会自动打开。",
            },cx))
            .child(crate::view::subdued(match prefs.launch_window {
                LaunchWindow::KeepOpen => "想少占内存又保留游戏日志，可以选「游戏结束后恢复启动器」。",
                _ => "正在下载或安装的内容会继续处理，任务完成后启动器才会退出。",
            }, cx))
            .child(crate::ui::row().mt_3().pt_4().border_t_1().border_color(cx.theme().border)
                .child(crate::ui::section("资源使用"))
                .child(crate::ui::explain("retention-guide","资源使用","选择启动器和服主管理器在切页后保留多少内容。","保留更多内容可以加快返回。自动特效也会随档位调整，想分开设置可前往外观。游戏本身的内存由启动设置决定。",cx)))
            .child(RadioGroup::horizontal("resource-policy")
                .children(Mode::ALL.map(Mode::label))
                .selected_index(Mode::ALL.iter().position(|mode| *mode == prefs.resources))
                .disabled(self.busy)
                .on_change(cx.listener(|s,i,_,cx| s.save(Change::Resources(Mode::ALL[*i]), cx))))
            .child(div().text_sm().child(prefs.resources.description()))
            .child(crate::ui::note(format!("界面效果　{} · {}",prefs.effects.label(),if prefs.effects.rich(prefs.resources){"完整光影"}else{"轻量光影"}),cx))
            .child(crate::view::subdued(
                "内存紧张时自动释放闲置内容。切换档位不限制下载或安装速度，也不改变磁盘缓存和游戏设置。",cx))
            .children(self.error.as_ref().map(|e| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone())
            }))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn visual_budget_follows_resources_only_when_requested() {
        for mode in super::Mode::ALL {
            assert!(super::Effects::Rich.rich(mode));
            assert!(!super::Effects::Simple.rich(mode));
            assert_eq!(super::Effects::default().rich(mode), mode != super::Mode::Economy);
        }
        let old: super::Preferences = serde_json::from_str(r#"{"resources":"economy","reduce_motion":true}"#).unwrap();
        assert_eq!(old.effects, super::Effects::Automatic);
        assert!(old.reduce_motion);
    }

    use super::{Change, LaunchWindow, Preferences, fs, persist, read};
    use crate::catalog_selection::{Choice, ProviderSet, Scope};
    use ylmcl_app::catalog_provider::CatalogProvider as Provider;
    use ylmcl_contract::AcquisitionCategory as Category;

    #[test]
    fn provider_subsets_survive_profile_reload_and_keep_independent_scopes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let packs = Scope::Player(Category::Modpack);
        let mods = Scope::Player(Category::Mod);
        let selected = Choice::Only(ProviderSet::of([Provider::Gtnh, Provider::Ftb]));
        persist(root, Change::Catalog(super::CatalogSource::Modrinth)).unwrap();
        persist(root, Change::CatalogProviders(packs, selected)).unwrap();
        persist(
            root,
            Change::CatalogProviders(Scope::ServerPlugin, Choice::Only(ProviderSet::default())),
        )
        .unwrap();
        let (panel, reloaded) = super::Panel::load(
            root.to_path_buf(),
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .handle()
                .clone(),
        );
        assert!(panel.error.is_none());
        assert_eq!(
            reloaded.sources.choice(packs, reloaded.catalog.id()),
            selected
        );
        assert_eq!(
            reloaded.sources.choice(mods, reloaded.catalog.id()),
            Choice::Only(ProviderSet::of([Provider::Modrinth]))
        );
        assert_eq!(
            reloaded.sources.choice(Scope::ServerPlugin, "all"),
            Choice::Only(ProviderSet::default())
        );
        assert_eq!(
            reloaded.sources.choice(Scope::ServerData, "all"),
            Choice::Default
        );
    }
    #[test]
    fn independent_edits_survive_restart_and_corrupt_data_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(read(root).unwrap(), Preferences::default());
        std::fs::create_dir_all(root.join("native-desktop")).unwrap();
        std::fs::write(
            root.join("native-desktop/workspace.json"),
            br#"{"launch_window":"keep_open","reduce_motion":true}"#,
        )
        .unwrap();
        persist(root, Change::Biome(super::Biome::Cherry)).unwrap();
        persist(root, Change::Theme(super::ColorMode::Light)).unwrap();
        assert_eq!(read(root).unwrap().launch_window, LaunchWindow::KeepOpen);
        persist(root, Change::Window(LaunchWindow::ExitWhenReady)).unwrap();
        persist(root, Change::Motion(true)).unwrap();
        assert_eq!(
            read(root).unwrap(),
            Preferences {
                launch_window: LaunchWindow::ExitWhenReady,
                reduce_motion: true,
                color: super::ColorMode::Light,
                biome: super::Biome::Cherry,
                ..Default::default()
            }
        );
        let p = root.join("native-desktop/workspace.json");
        fs::write(&p, b"bad").unwrap();
        assert!(persist(root, Change::Motion(false)).is_err());
        assert_eq!(fs::read(p).unwrap(), b"bad");
    }
}
