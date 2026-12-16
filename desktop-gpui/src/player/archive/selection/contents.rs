//! A read-only grouping over the same catalog indices used by the file inspector.
//! Never infer inclusion from a folder name, or bypass Item::reason.
use super::*;
use crate::ui;

#[derive(Default)]
struct Slice {
    indices: Arc<Vec<usize>>,
    selected: usize,
    bytes: u64,
    chosen_bytes: u64,
}
impl Slice {
    fn push(&mut self, idx: usize, size: u64) {
        Arc::make_mut(&mut self.indices).push(idx);
        self.bytes = self.bytes.saturating_add(size);
    }
    fn change(&mut self, size: u64, on: bool) {
        if on {
            self.selected += 1;
            self.chosen_bytes = self.chosen_bytes.saturating_add(size);
        } else {
            self.selected -= 1;
            self.chosen_bytes = self.chosen_bytes.saturating_sub(size);
        }
    }
    fn summary(&self) -> String {
        let n = self.indices.len();
        if self.selected == n {
            format!("已选 {n} 项 · {}", bytes(self.chosen_bytes))
        } else if self.selected == 0 {
            format!("{n} 项 · {}", bytes(self.bytes))
        } else {
            format!(
                "已选 {} / {n} · {}",
                self.selected,
                bytes(self.chosen_bytes)
            )
        }
    }
}
#[derive(Default)]
struct Category {
    all: Slice,
    children: BTreeMap<String, Slice>,
}
#[derive(Default)]
pub(super) struct Contents {
    categories: BTreeMap<&'static str, Category>,
    pub(super) selected_bytes: u64,
    pub(super) excluded: usize,
    opened: BTreeSet<&'static str>,
    pages: BTreeMap<&'static str, usize>,
}

const GROUPS: &[(&str, &str, &str)] = &[
    ("Mod", "模组", "可单独选择停用的模组"),
    ("配置", "模组设置", "模组和整合包的配置文件"),
    ("脚本", "脚本", "配方、任务和玩法脚本"),
    ("整合包重要数据", "整合包内容", "内置资源与数据包"),
    ("资源包", "资源包", "材质与界面"),
    ("光影", "光影包", "光影文件与预设"),
    ("世界", "单人世界", "按存档文件夹选择"),
    ("游戏设置", "游戏设置", "按键、视频和音量"),
    ("地图资料", "地图和路标", "探索记录与地图设置"),
    ("个人修改", "个人记录", "快捷栏、收藏和手册进度"),
    ("截图", "游戏截图", "游戏中拍摄的图片"),
    ("服务器列表", "多人服务器列表", "可能包含私人地址"),
    ("额外资料", "其他资料", "额外授权的目录"),
];

fn child(item: &ylmcl_app::export_selection::Item) -> &str {
    match item.group {
        "资源包" | "光影" | "世界" => item.path.split('/').nth(1).unwrap_or(&item.section),
        _ => match item.section.as_str() {
            "禁用 Mod" => "已停用的模组",
            "启用 Mod" => "已启用的模组",
            "Mod 设置" => "模组设置",
            other => other,
        },
    }
}

impl Contents {
    pub(super) fn new(c: &Catalog, p: &Plan) -> Self {
        let mut out = Self::default();
        out.opened.insert("Mod");
        for (idx, item) in c.items.iter().enumerate() {
            if item.reason(p.preset).is_some() {
                out.excluded += 1;
                continue;
            }
            let category = out.categories.entry(item.group).or_default();
            category.all.push(idx, item.size);
            let name = child(item);
            if !category.children.contains_key(name) {
                category.children.insert(name.to_owned(), Slice::default());
            }
            category
                .children
                .get_mut(name)
                .unwrap()
                .push(idx, item.size);
            if p.files.contains(&item.path) {
                out.change(item, true);
            }
        }
        out
    }
    // Every catalog index belongs to exactly one group and one child.
    // A single checkbox change never revisits thousands of unrelated files.
    pub(super) fn change(&mut self, item: &ylmcl_app::export_selection::Item, on: bool) {
        let group = self
            .categories
            .get_mut(item.group)
            .expect("selectable catalog group");
        let slice = group
            .children
            .get_mut(child(item))
            .expect("selectable catalog child");
        slice.change(item.size, on);
        group.all.change(item.size, on);
        self.selected_bytes = if on {
            self.selected_bytes.saturating_add(item.size)
        } else {
            self.selected_bytes.saturating_sub(item.size)
        };
    }
}

fn box_for(id: String, title: &str, s: &Slice, disabled: bool, cx: &Context<Editor>) -> Checkbox {
    let all = s.selected == s.indices.len();
    let indices = s.indices.clone();
    Checkbox::new(SharedString::from(id))
        .aria_label(title.to_owned())
        .checked(all)
        .indeterminate(!all && s.selected > 0)
        .disabled(disabled)
        .on_click(cx.listener(move |e, _, _, cx| e.bulk(&indices, !all, cx)))
}

impl Editor {
    pub(super) fn overview(&self, cx: &Context<Self>) -> Div {
        let review = self.review.is_some();
        let disabled = self.busy.is_some();
        let t = cx.theme();
        let mut content = ui::column().gap_0();
        for &(group, title, hint) in GROUPS {
            let Some(category) = self.contents.categories.get(group) else {
                continue;
            };
            if review && category.all.selected == 0 {
                continue;
            }
            let names = category.children.len();
            let expand =
                names > 1 || matches!(group, "资源包" | "光影" | "世界" | "额外资料" | "Mod");
            let open = self.contents.opened.contains(group);
            let label = if review {
                format!(
                    "{} 项 · {}",
                    category.all.selected,
                    bytes(category.all.chosen_bytes)
                )
            } else {
                category.all.summary()
            };
            let hint = if group == "世界" {
                let n = category
                    .children
                    .values()
                    .filter(|child| !review || child.selected > 0)
                    .count();
                format!("{n} 个存档文件夹")
            } else {
                hint.to_owned()
            };
            let mut head = ui::row()
                .w_full()
                .gap_3()
                .py_1()
                .border_t_1()
                .border_color(t.border.opacity(0.65));
            if !review {
                head = head.child(box_for(
                    format!("include-{group}"),
                    title,
                    &category.all,
                    disabled,
                    cx,
                ))
            }
            let mut line = ui::row()
                .w_full()
                .gap_3()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(ui::note(hint, cx).flex_1().truncate())
                .child(ui::note(label, cx).flex_shrink_0().text_color(
                    if category.all.selected > 0 {
                        t.primary
                    } else {
                        t.muted_foreground
                    },
                ));
            if expand {
                line = line.child(
                    ui::row()
                        .justify_center()
                        .size(px(24.))
                        .flex_shrink_0()
                        .rounded(px(7.))
                        .bg(t.foreground.opacity(0.085))
                        .child(ui::icon(if open {
                            assets::IconName::ChevronDown
                        } else {
                            assets::IconName::ChevronRight
                        })),
                );
                head = head.child(
                    Button::new(SharedString::from(format!("contents-{group}")))
                        .ghost()
                        .flex_1()
                        .min_w_0()
                        .h(px(37.))
                        .px_2()
                        .aria_expanded(open)
                        .accessibility_label(format!(
                            "{}{}",
                            if open { "收起" } else { "展开" },
                            title
                        ))
                        .child(line)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.contents.opened.remove(group) {
                                s.contents.opened.insert(group);
                            }
                            cx.notify()
                        })),
                );
            } else if !review {
                let indices = category.all.indices.clone();
                let add = category.all.selected != indices.len();
                head = head.child(
                    Button::new(SharedString::from(format!("pick-{group}")))
                        .ghost()
                        .h(px(37.))
                        .px_2()
                        .flex_1()
                        .min_w_0()
                        .accessibility_label(format!(
                            "{}{}",
                            if add { "选中" } else { "取消选择" },
                            title
                        ))
                        .disabled(disabled)
                        .child(line.child(div().w(px(24.))))
                        .on_click(cx.listener(move |s, _, _, cx| s.bulk(&indices, add, cx))),
                );
            } else {
                head = head.child(line.flex_1().h(px(37.)).px_2())
            }
            content = content.child(head);
            if !expand || !open {
                continue;
            }
            const PER_GROUP: usize = 10;
            let visible = |slice: &&Slice| !review || slice.selected > 0;
            let count = category.children.values().filter(visible).count();
            let pages = count.div_ceil(PER_GROUP).max(1);
            let page = self
                .contents
                .pages
                .get(group)
                .copied()
                .unwrap_or(0)
                .min(pages - 1);
            let mut inside = ui::column().gap_1().pl(px(36.)).pr_3().pb_2();
            for (idx, (name, slice)) in category
                .children
                .iter()
                .filter(|(_, s)| visible(s))
                .enumerate()
                .skip(page * PER_GROUP)
                .take(PER_GROUP)
            {
                let text = if review || slice.indices.len() == 1 {
                    bytes(if review {
                        slice.chosen_bytes
                    } else {
                        slice.bytes
                    })
                } else {
                    slice.summary()
                };
                let mut row = ui::row().w_full().h(px(30.));
                if review {
                    row = row.child(div().min_w_0().flex_1().truncate().child(name.clone()))
                } else {
                    let all = slice.selected == slice.indices.len();
                    let ids = slice.indices.clone();
                    let label = name.clone();
                    row = row.child(
                        Checkbox::new(SharedString::from(format!("include-{group}-{idx}")))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .aria_label(label.clone())
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .checked(all)
                            .indeterminate(!all && slice.selected > 0)
                            .disabled(disabled)
                            .on_click(cx.listener(move |s, _, _, cx| s.bulk(&ids, !all, cx))),
                    );
                }
                inside = inside.child(row.child(ui::note(text, cx).flex_shrink_0()));
            }
            if pages > 1 {
                let mut nav =
                    ui::row().child(ui::note(format!("第 {} / {pages} 页", page + 1), cx));
                for (verb, next) in [
                    ("上一页", page.checked_sub(1)),
                    ("下一页", (page + 1 < pages).then_some(page + 1)),
                ] {
                    nav = nav.child(
                        Button::new(SharedString::from(format!("contents-{group}-{verb}")))
                            .outline()
                            .label(verb)
                            .disabled(next.is_none())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(next) = next {
                                    s.contents.pages.insert(group, next);
                                    cx.notify()
                                }
                            })),
                    );
                }
                inside = inside.child(nav);
            }
            content = content.child(inside);
        }
        content
    }
}
