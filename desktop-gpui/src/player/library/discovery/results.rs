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
    Copy,
    Other,
}
impl Filter {
    fn accepts(self, item: &GameLocation) -> bool {
        match self {
            Self::All => true,
            Self::Native => item.layout == GameLayout::Versions,
            Self::Copy => item.layout == GameLayout::Prism,
            Self::Other => !matches!(item.layout, GameLayout::Versions | GameLayout::Prism),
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
    if (leaf.eq_ignore_ascii_case(".minecraft")
        || leaf.eq_ignore_ascii_case("minecraft")
        || leaf == "game")
        && let Some(parent) = root.parent().and_then(file)
    {
        if parent.eq_ignore_ascii_case("Roaming") {
            return "Minecraft".into();
        }
        if !parent.is_empty() {
            return parent;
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
    // Keep the drive and the nearest useful folder names. The original
    // unabridged path and identity remain available in the detail view.
    let chars = path.chars().count();
    if let Some((drive, rest)) = path.split_once(":\\")
        && drive.len() == 1
        && drive.as_bytes()[0].is_ascii_alphabetic()
    {
        let mut folders = rest.rsplit('\\').take(4).collect::<Vec<_>>();
        folders.reverse();
        let tail = folders.join("\\");
        if tail.len() < rest.len() && tail.chars().count() <= 54 {
            return format!("{drive}:\\…\\{tail}");
        }
    }
    if chars <= 62 {
        return path.to_owned();
    }
    format!(
        "{}…{}",
        path.chars().take(7).collect::<String>(),
        path.chars().skip(chars - 51).collect::<String>()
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
        for &index in &self.candidates {
            let location = &self.report.locations[index];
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
                .sort_by_cached_key(|i| priority(&self.report.locations[*i]));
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
            .filter(|&&i| self.report.locations[i].layout == GameLayout::Versions)
            .count();
        let copies = self
            .candidates
            .iter()
            .filter(|&&i| self.report.locations[i].layout == GameLayout::Prism)
            .count();
        let other = count - native - copies;
        let mut panel = ui::column().gap_3();
        if count > 4
            || self.location_filter != Filter::All
            || !self.find.read(cx).value().is_empty()
        {
            let mut row = ui::row().w_full().gap_1();
            for (key, label, which, visible, explanation) in [
                (
                    "result-all",
                    format!("全部 {count}"),
                    Filter::All,
                    true,
                    "查看所有找到的游戏和资料",
                ),
                (
                    "result-local",
                    format!("原地添加 {native}"),
                    Filter::Native,
                    native > 0,
                    "从原目录读取游戏，文件不用复制。管理这些游戏时会修改原文件。",
                ),
                (
                    "result-copy",
                    format!("导入副本 {copies}"),
                    Filter::Copy,
                    copies > 0,
                    "可以把游戏和存档复制到本机新位置，原启动器里的游戏保持原样。",
                ),
                (
                    "result-other",
                    format!("其他资料 {other}"),
                    Filter::Other,
                    other > 0,
                    "还缺少启动条件，查看来源和找回方法。",
                ),
            ] {
                if !visible && self.location_filter != which {
                    continue;
                }
                row = row.child(
                    Button::new(key)
                        .ghost()
                        .label(label)
                        .h(px(34.))
                        .rounded(px(8.))
                        .tooltip(explanation)
                        .toggled(self.location_filter == which)
                        .when(self.location_filter == which, |b| {
                            b.bg(t.primary.opacity(0.14)).text_color(t.primary)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.location_filter = which;
                            s.narrow_results(cx, true);
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(
                row.child(div().flex_1()).child(
                    div().w(px(240.)).min_w_0().child(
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
                    .filter_map(|index| {
                        s.matching
                            .get(index)
                            .and_then(|n| s.report.locations.get(*n))
                    })
                    .map(|entry| s.result_row(entry, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .w_full()
        .track_scroll(&self.candidate_scroll)
        .h(px(72.
            * shown.min(
                ((f32::from(w.viewport_size().height)
                    - if self.change_scope { 381. } else { 273. })
                    / 72.)
                    .floor()
                    .clamp(3., 10.) as usize,
            ) as f32));
        panel.child(
            div()
                .id("library-candidates-panel")
                .test_support()
                .bg(t.background.opacity(0.62))
                .rounded(px(11.))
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
        let tooltip = if item.layout == GameLayout::Prism {
            "查看副本中会包含哪些资料和需要的空间".to_owned()
        } else {
            format!("查看文件夹和使用方法\n{path}")
        };
        let mut row = ui::row()
            .w_full()
            .min_w_0()
            .h(px(72.))
            .px_3()
            .rounded(px(10.))
            .border_b_1()
            .border_color(t.border.opacity(0.55))
            .hover(|d| d.bg(ui::row_hover(t.secondary, cx)))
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
            .child(ui::row_body(
                Button::new(SharedString::from(format!("game-result:{path}")))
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
                                        d.child(ui::tag("可能是备份", t.muted_foreground))
                                    })
                                    .when(item.review, |d| {
                                        d.child(ui::tag("需核对", t.muted_foreground))
                                    }),
                            )
                            .child(ui::note(short_path(&path), cx).w_full().truncate()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.show_location(&target, w, cx))),
            ));
        if native {
            let root = item.root.clone();
            let scan = self
                .report
                .request
                .as_ref()
                .and(self.scan.as_ref())
                .map(|s| s.scan_id.clone());
            let review = item.review || historical(&item.root);
            let candidate = item.clone();
            row = row.child(
                Button::new(SharedString::from(format!(
                    "accept-library-candidate:{}",
                    root.display()
                )))
                .outline()
                .w(px(124.))
                .label(if review {
                    "先核对"
                } else {
                    "添加到游戏库"
                })
                .accessibility_label(format!(
                    "{} {}",
                    if review {
                        "核对目录"
                    } else {
                        "添加到游戏库"
                    },
                    root.display()
                ))
                .tooltip(if review {
                    "这里可能是备份，或有文件需要核对。先查看详情。"
                } else {
                    "文件留在原处，稍后管理游戏会修改这里的内容。启动前会再检查所需文件。"
                })
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if review {
                        s.show_location(&candidate, w, cx)
                    } else {
                        s.add(root.clone(), scan.clone(), cx)
                    }
                })),
            );
        } else if item.layout == GameLayout::Prism {
            let item = item.clone();
            row=row.child(Button::new(SharedString::from(format!("copy-prism:{path}"))).outline()
                .w(px(124.)).label("预览副本").tooltip("从这份 Prism 或 MultiMC 实例创建独立副本。先核对内容与空间，确认后再复制。")
                .disabled(self.busy)
                .on_click(cx.listener(move|s,_,w,cx|s.review_prism(&item,w,cx))));
        } else {
            let item = item.clone();
            row = row.child(
                Button::new(SharedString::from(format!("explain-game:{path}")))
                    .ghost()
                    .w(px(124.))
                    .label("查看方法")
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
        let owner = cx.weak_entity();
        let scan = self
            .report
            .request
            .as_ref()
            .and(self.scan.as_ref())
            .map(|s| s.scan_id.clone());
        let focus = w.focused(cx);
        w.open_dialog(cx,move|dlg,w,cx|{
            let root=item.root.clone();
            let reveal=root.clone();
            let parent=owner.clone();
            let id=scan.clone();
            let restore=focus.clone();
            let (why,import)=match item.layout{
                GameLayout::Versions=>("把这里的版本添加到游戏库，文件和存档会留在原处。以后管理游戏会修改这个目录。",false),
                GameLayout::Prism=>unreachable!("Prism opens its own independent copy review"),
                GameLayout::Modrinth=>("在 Modrinth App 里导出 .mrpack，再把它拖到启动器。这样可以按清单补齐依赖。",true),
                GameLayout::CurseForge=>("请先在 CurseForge 里导出整合包，再把 ZIP 拖到这里。仅凭这个目录无法确定全部依赖。",true),
                GameLayout::AtLauncher=>("请从 ATLauncher 导出兼容的整合包，再拖到这里。也可以继续在原启动器里游玩。",true),
                GameLayout::IndirectVersions=>("这里的版本目录是链接或云端占位。请找到它指向的本机目录，下载完整后再选择那个文件夹。",false),
                GameLayout::GameData=>("这里只找到了游戏资料。可以回到上一级文件夹继续找游戏，也可以把单个世界文件夹拖入窗口，导入一份已经装好的游戏。",false),
            };
            let native=item.layout==GameLayout::Versions;
            dlg.centered().w((w.viewport_size().width-px(42.)).min(px(556.)))
                .title(if native{"添加到游戏库"}else{"怎样找回这份游戏？"})
                .child(ui::column().gap_3()
                    .child(ui::row().child(ui::icon(if native{IconName::Gamepad2}else{IconName::Box}).text_color(cx.theme().primary))
                        .child(ui::section(name(&item)).truncate())
                        .child(ui::note(subtitle(&item),cx)))
                    .when(native&&historical(&root),|p|p.child(ui::message("这里可能是备份。希望保留原件时，请先复制到别处，再添加副本。",false,cx)))
                    .when(native&&item.review,|p|p.child(ui::message("部分版本信息或游戏文件不完整。添加后可能仍需修复才能启动。",false,cx)))
                    .child(div().text_sm().line_height(px(23.)).child(why))
                    .child(div().id("found-game-path").max_h(px(100.)).overflow_y_scroll().text_sm()
                        .bg(cx.theme().secondary).rounded(px(9.)).p_3().child(path_text(&root)))
                    .child(ui::row().child(Button::new("show-found-folder").ghost().label("查看文件夹")
                        .icon(ui::icon(IconName::FolderOpen)).on_click(move|_,_,cx|cx.reveal_path(&reveal)))
                        .child(div().flex_1())
                        .child(Button::new("dismiss-found-game").ghost().label(if native{"取消"}else{"关闭"}).on_click(|_,w,cx|w.close_dialog(cx)))
                        .when(native,|d|{let owner=parent.clone();d.child(Button::new("confirm-found-game").primary().label("沿用原目录添加")
                           .on_click(move |_,w,cx|{
                              w.close_dialog(cx);
                              let _=owner.update(cx,|s,cx|s.add(root.clone(),id.clone(),cx));
                           }))})
                        .when(import,|d|d.child(Button::new("import-found-pack").primary().label("选择导出的文件…")
                            .on_click(move|_,w,cx|{w.close_dialog(cx);let _=parent.update(cx,|_,cx|cx.emit(Changed::Import));}))))
                ).on_close(move|_,w,cx|if let Some(f)=restore.clone(){w.defer(cx,move|w,cx|if f.is_rendered(w){f.focus(w,cx)})})
        });
    }
}

#[cfg(test)]
mod location_labels {
    use super::short_path;
    #[test]
    fn the_drive_and_installation_remain_visible_in_short_paths() {
        let original = r"C:\Users\sample\Desktop\Minecraft\自定义目录\客户端\.minecraft";
        assert_eq!(
            short_path(original),
            r"C:\…\Minecraft\自定义目录\客户端\.minecraft"
        );
        assert_eq!(short_path(r"D:\Games\Sky"), r"D:\Games\Sky");
        assert!(short_path(&"库".repeat(90)).chars().count() < 62);
    }
}
