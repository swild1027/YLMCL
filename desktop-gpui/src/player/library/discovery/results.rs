use super::*;
use crate::ui;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::FluentBuilder as _,
};
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Filter {
    #[default]
    All,
    Native,
    Other,
}
impl Filter {
    fn accepts(self, item: &GameLocation) -> bool {
        match self {
            Self::All => true,
            Self::Native => item.layout == GameLayout::Versions,
            Self::Other => item.layout != GameLayout::Versions,
        }
    }
}

fn kind(layout: GameLayout) -> &'static str {
    match layout {
        GameLayout::Versions => "Minecraft",
        GameLayout::Prism => "Prism / MultiMC",
        GameLayout::CurseForge => "CurseForge",
        GameLayout::AtLauncher => "ATLauncher",
        GameLayout::Modrinth => "Modrinth App",
        GameLayout::IndirectVersions => "版本目录未展开",
        GameLayout::GameData => "游戏资料",
    }
}
fn name(item: &GameLocation) -> String {
    if let Some(name) = &item.name {
        return name.clone();
    }
    root_label(&item.root, kind(item.layout))
}

pub(super) fn root_label(root: &Path, fallback: &str) -> String {
    let file = |root: &Path| root.file_name().map(|n| n.to_string_lossy().into_owned());
    let leaf = file(root).unwrap_or_default();
    if leaf.eq_ignore_ascii_case(".minecraft")
        || leaf.eq_ignore_ascii_case("minecraft")
        || leaf == "game"
    {
        if let Some(parent) = root.parent().and_then(file) {
            if parent.eq_ignore_ascii_case("Roaming") {
                return "Minecraft".into();
            }
            if !parent.is_empty() {
                return parent;
            }
        }
    }
    if leaf.is_empty() {
        fallback.to_owned()
    } else {
        leaf
    }
}

fn path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}
fn short_path(path: &str) -> String {
    let count = path.chars().count();
    if count <= 62 {
        return path.to_owned();
    }
    format!(
        "{}…{}",
        path.chars().take(12).collect::<String>(),
        path.chars().skip(count - 45).collect::<String>()
    )
}

fn subtitle(item: &GameLocation) -> String {
    let description = match item.layout {
        GameLayout::Versions if item.versions > 1 => format!("{} 个版本", item.versions),
        GameLayout::Versions if item.minecraft.is_none() => "版本目录".into(),
        _ => kind(item.layout).into(),
    };
    match &item.minecraft {
        Some(release) => format!("{description} {release}"),
        None => description,
    }
}
fn historical(dir: &Path) -> bool {
    dir.components().any(|part| {
        let n = part.as_os_str();
        [
            "backups", "backup", "archive", "archives", "fixtures", "test-tmp", "target", "备份",
            "归档",
        ]
        .iter()
        .any(|v| n.eq_ignore_ascii_case(v))
    })
}

pub(super) fn priority(item: &GameLocation) -> (bool, u8) {
    let rank = match item.layout {
        GameLayout::Versions if !item.review => 0,
        GameLayout::Versions => 1,
        GameLayout::GameData | GameLayout::IndirectVersions => 3,
        _ => 2,
    };
    (historical(&item.root), rank)
}

impl Discovery {
    pub(super) fn narrow_results(&mut self, cx: &App, reset: bool) {
        let query = self.find.read(cx).value().trim().to_lowercase();
        self.matching.clear();
        for (index, location) in self.candidates.iter().enumerate() {
            if !self.location_filter.accepts(location) {
                continue;
            }
            if query.is_empty()
                || format!(
                    "{} {} {}",
                    name(location),
                    subtitle(location),
                    path_text(&location.root)
                )
                .to_lowercase()
                .contains(&query)
            {
                self.matching.push(index);
            }
        }
        if reset {
            self.matching
                .sort_by_key(|i| priority(&self.candidates[*i]));
            self.candidate_scroll = Default::default();
        }
    }

    pub(super) fn candidate_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let count = self.candidates.len();
        let shown = self.matching.len();
        let t = cx.theme();
        let native = self
            .candidates
            .iter()
            .filter(|v| v.layout == GameLayout::Versions)
            .count();
        let mut panel = ui::column().gap_2();
        if count > 4
            || self.location_filter != Filter::All
            || !self.find.read(cx).value().is_empty()
        {
            let mut row = ui::row().w_full().gap_1();
            for (key, label, which) in [
                ("result-all", format!("全部 {count}"), Filter::All),
                ("result-local", format!("可接入 {native}"), Filter::Native),
                (
                    "result-other",
                    format!("其他 {0}", count - native),
                    Filter::Other,
                ),
            ] {
                row = row.child(
                    Button::new(key)
                        .ghost()
                        .label(label)
                        .toggled(self.location_filter == which)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.location_filter = which;
                            s.narrow_results(cx, true);
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(
                row.child(div().flex_1()).child(
                    div().w(px(246.)).min_w_0().child(
                        Input::new(&self.find)
                            .id("game-result-search")
                            .aria_label("筛选找到的游戏")
                            .prefix(ui::icon(IconName::Search)),
                    ),
                ),
            );
        }
        if shown == 0 {
            return panel
                .child(ui::note("没有符合条件的位置。可以清空搜索或换个分类。", cx).py_2());
        }
        let list = uniform_list(
            "library-candidates",
            shown,
            cx.processor(|s, range: Range<usize>, _, cx| {
                range
                    .filter_map(|index| s.matching.get(index).and_then(|n| s.candidates.get(*n)))
                    .map(|entry| s.result_row(entry, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .w_full()
        .track_scroll(&self.candidate_scroll)
        .h(px(65.
            * shown.min(if w.viewport_size().height < px(710.) {
                3
            } else {
                4
            }) as f32));
        panel.child(
            div()
                .id("library-candidates-panel")
                .test_support()
                .bg(t.background.opacity(0.62))
                .rounded(px(11.))
                .px_3()
                .child(list),
        )
    }

    fn result_row(&self, item: &GameLocation, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let path = path_text(&item.root);
        let title = name(item);
        let label = subtitle(item);
        let native = item.layout == GameLayout::Versions;
        let art = match item.layout {
            GameLayout::Versions => IconName::Gamepad2,
            GameLayout::IndirectVersions => IconName::FolderSearch,
            GameLayout::GameData => IconName::Map,
            _ => IconName::Box,
        };
        let target = item.clone();
        let tooltip = format!("{title}\n{label}\n{path}");
        let mut row = ui::row()
            .w_full()
            .min_w_0()
            .h(px(65.))
            .border_b_1()
            .border_color(t.border.opacity(0.55))
            .gap_3()
            .child(
                div()
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if native {
                        t.primary.opacity(0.09)
                    } else {
                        t.secondary
                    })
                    .child(ui::icon(art).text_color(if native {
                        t.primary
                    } else {
                        t.muted_foreground
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("game-result:{path}")))
                    .ghost()
                    .p_0()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_start()
                    .accessibility_label(format!("查看找到的游戏 {title} · {path}"))
                    .tooltip(tooltip)
                    .child(
                        ui::column()
                            .w_full()
                            .items_start()
                            .gap_1()
                            .child(
                                ui::row()
                                    .min_w_0()
                                    .w_full()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(ui::note(label, cx).truncate())
                                    .when(historical(&item.root), |d| {
                                        d.child(ui::tag("可能是备份或测试", t.muted_foreground))
                                    })
                                    .when(item.review, |d| {
                                        d.child(ui::tag("需核对", t.muted_foreground))
                                    }),
                            )
                            .child(ui::note(short_path(&path), cx).w_full().truncate()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.show_location(&target, w, cx))),
            );
        if native {
            let root = item.root.clone();
            let scan = self
                .report
                .request
                .as_ref()
                .and(self.scan.as_ref())
                .map(|s| s.scan_id.clone());
            row = row.child(
                Button::new(SharedString::from(format!(
                    "accept-library-candidate:{}",
                    root.display()
                )))
                .outline()
                .label("接入游戏库")
                .accessibility_label(format!("加入版本库：{}", root.display()))
                .tooltip("使用原目录里的版本。接入后仍需核对客户端文件、加载器和 Java。")
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, _, cx| s.add(root.clone(), scan.clone(), cx))),
            );
        } else if item.layout == GameLayout::Prism {
            let item = item.clone();
            row=row.child(Button::new(SharedString::from(format!("copy-prism:{path}"))).outline()
                .label("预览导入").tooltip("从这份 Prism 或 MultiMC 实例创建独立副本。先核对内容与空间，确认后再复制。")
                .disabled(self.busy)
                .on_click(cx.listener(move|s,_,w,cx|s.review_prism(&item,w,cx))));
        } else {
            let item = item.clone();
            row = row.child(
                Button::new(SharedString::from(format!("explain-game:{path}")))
                    .ghost()
                    .label("如何使用")
                    .icon(ui::icon(IconName::ChevronRight))
                    .on_click(cx.listener(move |s, _, w, cx| s.show_location(&item, w, cx))),
            );
        }
        row
    }

    fn show_location(&self, item: &GameLocation, w: &mut Window, cx: &mut Context<Self>) {
        if item.layout == GameLayout::Prism {
            self.review_prism(item, w, cx);
            return;
        }
        let item = item.clone();
        let restore = w.focused(cx);
        let owner = cx.weak_entity();
        w.open_dialog(cx,move|dlg,w,cx|{
            let path=item.root.clone();
            let dir=path.clone();
            let who=owner.clone();
            let (text,can_import)=match item.layout{
                GameLayout::Versions=>("这里有 Minecraft 版本清单。接入会在游戏库登记原目录，不会复制或移动文件。游戏库会逐个检查版本，启动时再核对身份和 Java。",false),
                GameLayout::Prism=>("这是 Prism Launcher 或 MultiMC 的实例。请在原启动器导出这一份实例，再导入它的 ZIP。原目录和存档仍由原启动器管理。",true),
                GameLayout::Modrinth=>("这是 Modrinth 的游戏目录。请在 Modrinth App 里导出为 .mrpack，再导入整合包。目录本身不能证明游戏版本和依赖已齐全。",true),
                GameLayout::CurseForge=>("这是 CurseForge 的游戏实例。请在原启动器导出整合包，再导入 ZIP。仅靠本地实例描述无法还原全部依赖。",true),
                GameLayout::AtLauncher=>("这是 ATLauncher 的实例目录。请从原启动器导出支持的整合包，或保留在原启动器里游玩。此处没有可直接接入的版本目录。",true),
                GameLayout::IndirectVersions=>("这里的 versions 是链接或占位目录。查找没有进入它指向的位置。请确认实际文件所在的本机目录，再从那里查找。",false),
                GameLayout::GameData=>("发现了游戏资料，但没有读到可识别的版本清单。请在原启动器确认位置，或选择上一级文件夹继续查找。不要把存档文件夹当成完整的游戏。",false),
            };
            let focus=restore.clone();
            dlg.centered().w((w.viewport_size().width-px(42.)).min(px(568.)))
                .title("找到的游戏")
                .child(ui::column().gap_3()
                    .child(ui::row().child(ui::icon(IconName::Box).text_color(cx.theme().primary))
                        .child(ui::section(name(&item)).truncate()))
                    .child(ui::note(subtitle(&item),cx))
                    .child(div().text_sm().line_height(px(23.)).child(text))
                    .child(div().id("found-game-path").max_h(px(100.)).overflow_y_scroll().text_sm()
                        .bg(cx.theme().secondary).rounded(px(9.)).p_3().child(path_text(&path)))
                    .child(ui::row().child(Button::new("show-found-folder").ghost().label("查看所在位置")
                        .icon(ui::icon(IconName::FolderOpen)).on_click(move|_,_,cx|cx.reveal_path(&dir)))
                        .child(div().flex_1())
                        .child(Button::new("dismiss-found-game").ghost().label("关闭").on_click(|_,w,cx|w.close_dialog(cx)))
                        .when(can_import,|d|d.child(Button::new("import-found-pack").primary().label("导入整合包…")
                            .on_click(move|_,w,cx|{w.close_dialog(cx);let _=who.update(cx,|_,cx|cx.emit(Changed::Import));}))))
                ).on_close(move|_,w,cx|if let Some(f)=focus.clone(){w.defer(cx,move|w,cx|f.focus(w,cx))})
        });
    }
}
