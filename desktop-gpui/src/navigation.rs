//! Shared player keyboard navigation. The popup highlights a destination but
//! changes workspace only after confirmation, never while the user types.
#[cfg(all(test, feature = "headless-ui"))]
mod dialog_keys;
pub(crate) mod history;
use crate::{Desktop, Page};
use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    assets::IconName as Glyph,
    component::{
        ActiveTheme, Icon, IndexPath, WindowExt,
        list::{List, ListDelegate, ListEvent, ListItem, ListState},
    },
    *,
};
actions!(
    ylmcl_launcher,
    [
        QuickGo,
        DownloadGame,
        LauncherPreferences,
        RevealNavigation,
        GoBack,
        GoForward
    ]
);
/// A child command can leave or snapshot its own workspace. Run it after
/// the caller's entity borrow ends and only for the page that requested it.
pub(crate) fn after_event(
    owner: WeakEntity<Desktop>,
    window: AnyWindowHandle,
    expected: Page,
    cx: &mut App,
    f: impl FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) {
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, w, cx| {
            owner.update(cx, |s, cx| {
                if s.page == expected {
                    f(s, w, cx)
                }
            })
        });
    });
}
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        // A Dialog-wide Confirm runs before GPUI can deliver the focused
        // button's native Enter press. It can even accept an alert while
        // Cancel is focused. Remove only that key binding. Explicit footer
        // actions, Esc, and the deeper picker/input bindings remain intact.
        KeyBinding::new(
            "enter",
            Unbind(gpui_kit::base::actions::Confirm::name_for_type().into()),
            Some("Dialog"),
        ),
        KeyBinding::new("alt-left", GoBack, Some("PlayerWorkspace")),
        KeyBinding::new("alt-right", GoForward, Some("PlayerWorkspace")),
        KeyBinding::new("ctrl-k", QuickGo, Some("PlayerWorkspace")),
        KeyBinding::new("ctrl-n", DownloadGame, Some("PlayerWorkspace")),
        KeyBinding::new("ctrl-,", LauncherPreferences, Some("PlayerWorkspace")),
        KeyBinding::new("f12", RevealNavigation, Some("PlayerWorkspace")),
    ]);
}
#[derive(Clone, Copy)]
enum Destination {
    Home,
    Library,
    Catalog,
    Java,
    Diagnostics,
    Settings,
    Section(crate::settings::Tab),
    Worlds,
    Game,
    Import,
    Tasks,
    Wardrobe,
    Accounts,
    Operator,
}
#[derive(Clone, Copy)]
struct Command {
    to: Destination,
    name: &'static str,
    keywords: &'static str,
    key: &'static str,
    icon: Glyph,
}
const COMMANDS: &[Command] = &[
    Command {
        to: Destination::Home,
        name: "游玩",
        keywords: "首页 启动 开始游戏",
        key: "",
        icon: Glyph::Gamepad2,
    },
    Command {
        to: Destination::Library,
        name: "游戏库",
        keywords: "游戏实例 实例库 版本 管理 已安装 目录 扫描",
        key: "",
        icon: Glyph::Box,
    },
    Command {
        to: Destination::Catalog,
        name: "发现",
        keywords: "下载中心 原版 安装 游戏版本 模组 Mod 材质包 光影包 资源",
        key: "",
        icon: Glyph::Download,
    },
    Command {
        to: Destination::Java,
        name: "Java 环境",
        keywords: "java jre jdk 下载 运行库",
        key: "",
        icon: Glyph::Coffee,
    },
    Command {
        to: Destination::Diagnostics,
        name: "运行与诊断",
        keywords: "日志 崩溃 排错 会话",
        key: "",
        icon: Glyph::Terminal,
    },
    Command {
        to: Destination::Settings,
        name: "设置",
        keywords: "偏好 启动器",
        key: "Ctrl ,",
        icon: Glyph::Settings2,
    },
    Command {
        to: Destination::Game,
        name: "下载游戏",
        keywords: "新建 原版 Minecraft Fabric Forge",
        key: "Ctrl N",
        icon: Glyph::Box,
    },
    Command {
        to: Destination::Import,
        name: "导入整合包",
        keywords: "本地 mrpack zip",
        key: "",
        icon: Glyph::PackagePlus,
    },
    Command {
        to: Destination::Tasks,
        name: "下载任务",
        keywords: "进度 暂停 重试 历史",
        key: "",
        icon: Glyph::Download,
    },
    Command {
        to: Destination::Accounts,
        name: "玩家与账号",
        keywords: "微软 LittleSkin 离线 登录 默认 启动身份 角色",
        key: "",
        icon: Glyph::Users,
    },
    Command {
        to: Destination::Wardrobe,
        name: "玩家衣柜",
        keywords: "人物 皮肤 外观",
        key: "",
        icon: Glyph::Gamepad2,
    },
    Command {
        to: Destination::Worlds,
        name: "世界备份与恢复",
        keywords: "存档 世界 备份 还原 恢复 归档 独立副本 世界历史 找回存档 存档管理",
        key: "",
        icon: Glyph::ArchiveRestore,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Look),
        name: "外观与动效",
        keywords: "主题 配色 生物群系 深色 浅色 动画 特效 简化",
        key: "",
        icon: Glyph::Palette,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Scene),
        name: "首页与音乐",
        keywords: "背景 图片 自定义 导航 标题栏 布局 音乐 订阅 取景",
        key: "",
        icon: Glyph::Gamepad2,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Game),
        name: "游戏默认值",
        keywords: "内存 JVM 启动条件 隔离 GC 分辨率 游戏窗口",
        key: "",
        icon: Glyph::Cpu,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Window),
        name: "窗口与资源使用",
        keywords: "启动器窗口 后台 游戏结束后 恢复 性能 均衡 节约 档位",
        key: "",
        icon: Glyph::Monitor,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Download),
        name: "下载与来源",
        keywords: "偏好 社区 凭据 CurseForge 并发 限速 下载源 镜像",
        key: "",
        icon: Glyph::Download,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Storage),
        name: "存储中心",
        keywords: "占用 清理 缓存 空间 路径 旧位置 磁盘 存储共享 硬链接 硬连接 独立复制 快速克隆 块克隆 写时复制 ReFS CoW NTFS Mod",
        key: "",
        icon: Glyph::HardDrive,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Maintenance),
        name: "更新与通知",
        keywords: "维护 版本公告 订阅 自动更新",
        key: "",
        icon: Glyph::Bell,
    },
    Command {
        to: Destination::Section(crate::settings::Tab::Backup),
        name: "迁移与重置",
        keywords: "偏好 设置备份 导出 恢复 迁入 重置 媒体",
        key: "",
        icon: Glyph::Archive,
    },
    Command {
        to: Destination::Operator,
        name: "服主控制台",
        keywords: "服务器 开服 终端 套件",
        key: "",
        icon: Glyph::Server,
    },
];
struct Entries {
    matches: Vec<usize>,
    cursor: Option<IndexPath>,
}
impl ListDelegate for Entries {
    type Item = ListItem;
    fn items_count(&self, _: usize, _: &App) -> usize {
        self.matches.len()
    }
    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.cursor = ix
    }
    fn perform_search(
        &mut self,
        q: &str,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        let q = q.trim().to_lowercase();
        self.matches = (0..COMMANDS.len())
            .filter(|&i| {
                let c = &COMMANDS[i];
                let words = format!("{} {}", c.name, c.keywords).to_lowercase();
                q.split_whitespace().all(|word| words.contains(word))
            })
            .collect();
        Task::ready(())
    }
    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let c = COMMANDS[*self.matches.get(ix.row)?];
        Some(
            ListItem::new(c.name)
                .selected(self.cursor == Some(ix))
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .child(
                    div()
                        .id("destination")
                        .role(Role::ListBoxOption)
                        .aria_label(c.name)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_3()
                        .py_1()
                        .child(
                            Icon::from(c.icon)
                                .size(px(17.))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(div().flex_1().child(c.name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(c.key),
                        ),
                ),
        )
    }
    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
            .p_4()
            .text_color(cx.theme().muted_foreground)
            .child("没有匹配的页面或操作。")
    }
}
struct Palette {
    list: Entity<ListState<Entries>>,
    _sub: Subscription,
}
impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                List::new(&self.list)
                    .max_h(px(360.))
                    .search_placeholder("输入页面或操作")
                    .paddings(Edges::all(px(4.))),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("方向键选择 · Enter 打开 · Esc 关闭"),
            )
    }
}
impl Desktop {
    pub(crate) fn show_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Operator || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        self.before_page(Page::Settings, cx);
        let sample = self.shelf.as_ref().and_then(|s| s.current()).map(|row| {
            (
                row.instance.name.clone(),
                crate::player::subtitle(&row.instance),
            )
        });
        self.home_scene.update(cx, |s, cx| {
            s.set_sample(sample, cx);
            s.ensure_loaded(cx);
        });
        self.home_layout.update(cx, |s, cx| s.prepare(w, cx));
        self.chrome.update(cx, |s, cx| s.prepare(w, cx));
        if self.settings_page.is_none() {
            let owner = cx.weak_entity();
            self.settings_page =
                Some(cx.new(|cx| crate::settings::Workspace::new(self, owner, cx)));
        }
        self.set_page(Page::Settings, cx);
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }
    pub(crate) fn quick_go(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) || self.page == Page::Operator {
            return;
        }
        let owner = cx.weak_entity();
        let list = cx.new(|cx| {
            ListState::new(
                Entries {
                    matches: (0..COMMANDS.len()).collect(),
                    cursor: None,
                },
                w,
                cx,
            )
            .searchable(true)
        });
        let handle = w.window_handle();
        list.update(cx, |l, cx| {
            l.set_selected_index(Some(IndexPath::default().row(0)), w, cx)
        });
        let form = cx.new(|cx| {
            let sub = cx.subscribe(&list, move |_, list, e: &ListEvent, cx| match e {
                ListEvent::Confirm(ix) => {
                    let Some(to) = list
                        .read(cx)
                        .delegate()
                        .matches
                        .get(ix.row)
                        .map(|i| COMMANDS[*i].to)
                    else {
                        return;
                    };
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, w, cx| {
                            w.close_dialog(cx);
                            let _ = owner.update(cx, |s, cx| s.go(to, w, cx));
                        });
                    });
                }
                ListEvent::Cancel => cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, w, cx| w.close_dialog(cx));
                }),
                _ => {}
            });
            Palette {
                list: list.clone(),
                _sub: sub,
            }
        });
        w.open_dialog(cx, move |d, _, _| {
            d.centered()
                .w(px(545.))
                .title("快速前往")
                .child(form.clone())
        });
        w.defer(cx, move |w, cx| list.update(cx, |l, cx| l.focus(w, cx)));
    }
    fn go(&mut self, to: Destination, w: &mut Window, cx: &mut Context<Self>) {
        match to {
            Destination::Home => self.home(cx),
            Destination::Library => self.open_library(w, cx),
            Destination::Catalog | Destination::Game => self.open_catalog(w, cx),
            Destination::Java => self.open_java(w, cx),
            Destination::Diagnostics => self.open_diagnostics(None, w, cx),
            Destination::Settings => self.show_preferences(w, cx),
            Destination::Section(tab) => {
                self.show_preferences(w, cx);
                if self.page == Page::Settings
                    && let Some(s) = &self.settings_page
                {
                    s.update(cx, |s, cx| s.select(tab, w, cx));
                }
            }
            Destination::Worlds => crate::player::history::open(
                self.service.clone(),
                self.files.clone(),
                cx.weak_entity(),
                None,
                w,
                cx,
            ),
            Destination::Import => self.import_pack(w, cx),
            Destination::Tasks => self.open_transfers(None, cx),
            Destination::Accounts => self.open_accounts(w, cx),
            Destination::Wardrobe => self.open_wardrobe(false, w, cx),
            Destination::Operator => {
                if self.modules.read(cx).installed() {
                    self.open_operator(w, cx)
                } else {
                    crate::modules::Modules::show(&self.modules, w, cx)
                }
            }
        }
    }
}
