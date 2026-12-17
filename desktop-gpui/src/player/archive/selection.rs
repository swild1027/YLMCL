use super::*;
use crate::{
    player::checklist,
    settings::{muted, section, title},
    transfers::bytes,
};
use gpui_kit::component::{
    Selectable,
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use std::collections::{BTreeMap, BTreeSet};
use ylmcl_app::export_selection::{Catalog, Origin, Plan, Preset, Restore, Review};

fn line() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
impl Panel {
    pub(super) fn selection_bar(&self, cx: &Context<Self>) -> Div {
        use crate::ui;
        if let Some(editor) = &self.editor {
            return ui::row()
                .child(
                    Button::new("export-select")
                        .outline()
                        .icon(ui::icon(assets::IconName::ArrowLeft))
                        .label("返回导出选项")
                        .disabled(editor.read(cx).busy.is_some())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.editor = None;
                            cx.notify()
                        })),
                )
                .child(div().flex_1())
                .child(ui::note("仅导出副本，原游戏保持不变", cx));
        }
        let previous = self
            .manager
            .read(cx)
            .editors
            .get(&self.id)
            .map(|e| e.read(cx));
        let card = |index: usize, preset: Preset, glyph: assets::IconName, detail: &'static str| {
            let title = purpose(preset);
            let resume = previous.is_some_and(|s| s.catalog.is_some() && s.plan.preset == preset);
            Button::new(("preset", index))
                .outline()
                .flex_1()
                .min_w_0()
                .h(px(88.))
                .rounded(px(12.))
                .px_4()
                .accessibility_label(title)
                .child(
                    ui::row()
                        .w_full()
                        .gap_3()
                        .child(ui::icon(glyph).size(px(22.)).text_color(cx.theme().primary))
                        .child(
                            ui::column()
                                .flex_1()
                                .gap_1()
                                .child(
                                    ui::row().child(ui::section(title)).when(resume, |r| {
                                        r.child(ui::tag("继续", cx.theme().primary))
                                    }),
                                )
                                .child(ui::note(detail, cx).truncate()),
                        )
                        .child(ui::icon(assets::IconName::ChevronRight)),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    let editor = s.open_selection(w, cx);
                    editor.update(cx, |e, cx| {
                        if e.busy.is_none() && !resume {
                            e.restore = None;
                            e.extra_open = false;
                            e.preset(preset, w, cx)
                        }
                    });
                    cx.notify()
                }))
        };
        ui::column()
            .gap_3()
            .child(
                ui::toolbar().child(ui::section("你想怎样导出？")).child(
                    Button::new("restore-archive")
                        .outline()
                        .icon(ui::icon(assets::IconName::FolderInput))
                        .label("从备份恢复…")
                        .tooltip("解压到新目录，保留原有文件")
                        .on_click(cx.listener(|s, _, w, cx| {
                            let editor = s.open_selection(w, cx);
                            editor.update(cx, |e, cx| e.pick(Action::Restore, cx));
                            cx.notify()
                        })),
                ),
            )
            .child(
                ui::row()
                    .gap_3()
                    .child(card(
                        0,
                        Preset::Share,
                        assets::IconName::Package,
                        "做成整合包，不带个人存档",
                    ))
                    .child(card(
                        1,
                        Preset::Private,
                        assets::IconName::HardDrive,
                        "带上模组、设置和存档",
                    )),
            )
            .child(
                ui::row()
                    .gap_3()
                    .child(card(
                        2,
                        Preset::Personal,
                        assets::IconName::UserRound,
                        "优先选中世界、设置和个人记录",
                    ))
                    .child(card(
                        3,
                        Preset::Custom,
                        assets::IconName::SlidersHorizontal,
                        "从空白开始，按需勾选",
                    )),
            )
            .when(previous.is_some_and(|e| e.catalog.is_some()), |d| {
                d.child(ui::note("选择其他用途会重新勾选内容。", cx))
            })
            .child(
                line()
                    .child(
                        Button::new("export-public")
                            .outline()
                            .icon(ui::icon(assets::IconName::FileText))
                            .label("只分享下载清单…")
                            .tooltip("只列出有公开来源的下载引用，不打包游戏文件")
                            .on_click(cx.listener(|s, _, w, cx| {
                                checklist::open(s.target(cx), checklist::Purpose::Recipe, w, cx)
                            })),
                    )
                    .child(
                        Button::new("load-saved-selection")
                            .outline()
                            .label("读取勾选方案…")
                            .on_click(cx.listener(|s, _, w, cx| {
                                let editor = s.open_selection(w, cx);
                                editor.update(cx, |e, cx| e.pick(Action::Load, cx));
                                cx.notify()
                            })),
                    ),
            )
    }
    pub(in crate::player) fn dropped_plan(
        &mut self,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.open_selection(w, cx);
        editor.update(cx, |e, cx| e.choose_input(Action::Load, Some(path), cx));
        cx.notify();
    }
    fn target(&self, cx: &App) -> checklist::Target {
        let m = self.manager.read(cx);
        checklist::Target {
            id: self.id.clone(),
            name: Some(self.title.clone()),
            directory: m.directory.clone(),
            service: m.service.clone(),
            files: m.files.clone(),
        }
    }
    fn open_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Entity<Editor> {
        let t = self.target(cx);
        let id = self.id.clone();
        let editor = self.manager.update(cx, |m, cx| {
            // Keep active jobs alive when leaving the panel, but do not pin every scanned inventory.
            m.editors
                .retain(|key, editor| *key == id || editor.read(cx).busy.is_some());
            m.editors
                .entry(id)
                .or_insert_with(|| cx.new(|cx| Editor::new(t, w, cx)))
                .clone()
        });
        self.editor = Some(editor.clone());
        editor
    }
}

enum Action {
    Save,
    Load,
    Publish,
    Restore,
    Extract,
}
enum Outcome {
    Saved(String),
    Plan(Plan),
    Restoring(Arc<Restore>),
    Done(String),
}
#[derive(PartialEq, Clone, Copy)]
enum View {
    All,
    Selected,
    Omitted,
}
pub(super) struct Editor {
    target: checklist::Target,
    catalog: Option<Arc<Catalog>>,
    plan: Plan,
    review: Option<Arc<Review>>,
    restore: Option<Arc<Restore>>,
    filter: Entity<InputState>,
    load_filter: bool,
    _sub: Subscription,
    group: Option<&'static str>,
    section: Option<String>,
    section_page: usize,
    view: View,
    page: usize,
    busy: Option<&'static str>,
    notice: Option<Result<String, String>>,
    allowed: bool,
    extra_open: bool,
    advanced: bool,
    contents: contents::Contents,
    inspect_files: bool,
}
impl Editor {
    fn new(target: checklist::Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter =
            cx.new(|cx| InputState::new(w, cx).placeholder("路径包含词、mods/*、*.jar、!排除词"));
        let sub = cx.subscribe(&filter, |s: &mut Self, i, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.plan.filter = i.read(cx).value().to_string();
                s.section_page = 0;
                s.section = None;
                s.page = 0;
                cx.notify()
            }
        });
        Self {
            target,
            catalog: None,
            plan: Plan::new(&Catalog::default(), Preset::Share),
            review: None,
            restore: None,
            filter,
            load_filter: false,
            _sub: sub,
            group: None,
            section: None,
            section_page: 0,
            view: View::All,
            page: 0,
            busy: None,
            notice: None,
            allowed: false,
            extra_open: false,
            advanced: false,
            contents: Default::default(),
            inspect_files: false,
        }
    }
    fn reset_view(&mut self) {
        self.group = None;
        self.section = None;
        self.section_page = 0;
        self.page = 0;
        self.view = View::All;
    }
    fn edit(&mut self) {
        self.review = None;
        self.allowed = false;
        self.notice = None;
    }
    fn scan(&mut self, preset: Option<Preset>, extra: BTreeSet<String>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.edit();
        self.reset_view();
        if let Some(p) = preset {
            self.plan.preset = p;
        }
        self.busy = Some("正在核对文件和来源…");
        let t = self.target.clone();
        let keep = preset.is_none().then(|| self.plan.clone());
        let task = t.files.run(move || {
            let c = t
                .service
                .export_catalog(&t.id, &extra)
                .map_err(|e| e.message)?;
            let mut p = keep.unwrap_or_else(|| Plan::new(&c, preset.unwrap_or(Preset::Custom)));
            p.extra = extra;
            let old = p.files.len();
            if preset.is_none() {
                p.files.retain(|name| {
                    c.items
                        .binary_search_by(|i| i.path.cmp(name))
                        .is_ok_and(|idx| c.items[idx].reason(p.preset).is_none())
                });
            }
            let removed = old - p.files.len();
            let contents = contents::Contents::new(&c, &p);
            Ok::<_, String>((c, p, contents, removed))
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match r {
                    Err(e) => s.notice = Some(Err(e)),
                    Ok((c, p, contents, removed)) => {
                        if removed > 0 {
                            s.notice = Some(Ok(format!("已移除 {removed} 个缺失或不允许的选择。")))
                        }
                        s.contents = contents;
                        s.plan = p;
                        s.catalog = Some(Arc::new(c));
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    fn preset(&mut self, p: Preset, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.filter.update(cx, |i, cx| i.set_value("", w, cx));
        self.edit();
        self.reset_view();
        self.inspect_files = false;
        if let Some(c) = &self.catalog {
            self.plan = Plan::new(c, p);
            self.contents = contents::Contents::new(c, &self.plan);
            cx.notify()
        } else {
            self.scan(Some(p), BTreeSet::new(), cx)
        }
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(c) = self.catalog.clone() else {
            return;
        };
        let p = self.plan.clone();
        let t = self.target.clone();
        self.busy = Some("正在校验选中文件…");
        self.edit();
        let task = t
            .files
            .run(move || t.service.review_export(&c, &p).map_err(|e| e.message));
        cx.spawn(async move |v, cx| {
            let result = task.await.and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(r) => {
                        s.inspect_files = false;
                        s.review = Some(Arc::new(r));
                        s.reset_view();
                        s.view = View::Selected;
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn pick(&mut self, action: Action, cx: &mut Context<Self>) {
        self.choose_input(action, None, cx)
    }
    fn choose_input(&mut self, action: Action, supplied: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let plan = matches!(action, Action::Save).then(|| self.plan.clone());
        let t = self.target.clone();
        let review = self.review.clone();
        let restore = self.restore.clone();
        let allowed = self.allowed;
        self.notice = None;
        self.busy = Some("正在选择位置…");
        let dir = t.directory.clone();
        let picker: std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<PathBuf>, String>>>,
        > = match action {
            Action::Load | Action::Restore | Action::Extract => {
                let folder = matches!(action, Action::Extract);
                let rx = crate::intake::select(
                    cx,
                    supplied,
                    PathPromptOptions {
                        files: !folder,
                        directories: folder,
                        multiple: false,
                        prompt: Some(
                            match action {
                                Action::Load => "读取导出方案 JSON",
                                Action::Extract => "选择父目录，将新建 Minecraft-资料",
                                _ => "选择私人迁移或旧版导出 ZIP",
                            }
                            .into(),
                        ),
                    },
                );
                Box::pin(async move { Ok(rx.await?.and_then(|p| p.into_iter().next())) })
            }
            _ => {
                let name = if matches!(action, Action::Save) {
                    "export-plan.json".into()
                } else {
                    suggested_name(
                        t.name.as_deref().unwrap_or("Minecraft"),
                        if self.plan.preset == Preset::Share {
                            Kind::Zip
                        } else {
                            Kind::GameData
                        },
                    )
                };
                let rx = cx.prompt_for_new_path(&dir, Some(&name));
                Box::pin(async move {
                    rx.await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
                })
            }
        };
        cx.spawn(async move |v, cx| {
            let result = match picker.await {
                Ok(Some(path)) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = Some("正在处理文件…");
                        cx.notify()
                    });
                    t.files
                        .run(move || -> Result<Outcome, String> {
                            match action {
                                Action::Save => {
                                    plan.ok_or("缺少导出方案")?
                                        .save(&path)
                                        .map_err(|e| e.message)?;
                                    Ok(Outcome::Saved(format!("已保存方案 {}", path.display())))
                                }
                                Action::Load => {
                                    Plan::load(&path).map(Outcome::Plan).map_err(|e| e.message)
                                }
                                Action::Restore => Restore::inspect(&path)
                                    .map(|r| Outcome::Restoring(Arc::new(r)))
                                    .map_err(|e| e.message),
                                Action::Extract => {
                                    let dest = path.join("Minecraft-资料");
                                    restore
                                        .ok_or("请重新预览")?
                                        .extract(&dest)
                                        .map_err(|e| e.message)?;
                                    Ok(Outcome::Done(format!(
                                        "已独立解包到 {}。请在兼容环境中使用。",
                                        dest.display()
                                    )))
                                }
                                Action::Publish => {
                                    let path = export_destination(path, Kind::Zip)?;
                                    let receipt = t
                                        .service
                                        .write_reviewed_export(
                                            review.as_deref().ok_or("请重新预览")?,
                                            &path,
                                            allowed,
                                        )
                                        .map_err(|e| e.message)?;
                                    Ok(Outcome::Done(format!(
                                        "已导出 {} 项 · {} · {}",
                                        receipt.entries,
                                        bytes(receipt.bytes),
                                        path.display()
                                    )))
                                }
                            }
                        })
                        .await
                        .and_then(|r| r)
                        .map(Some)
                }
                other => other.map(|_| None),
            };
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(Some(Outcome::Saved(msg))) => s.notice = Some(Ok(msg)),
                    Ok(Some(Outcome::Done(msg))) => {
                        s.review = None;
                        s.restore = None;
                        s.allowed = false;
                        s.notice = Some(Ok(msg));
                        s.reset_view();
                    }
                    Ok(Some(Outcome::Restoring(r))) => {
                        s.restore = Some(r);
                        s.page = 0;
                    }
                    Ok(Some(Outcome::Plan(p))) => {
                        s.edit();
                        s.reset_view();
                        s.advanced = true;
                        s.plan = p;
                        s.load_filter = true;
                        // A file cannot authorize enumeration of new roots. Ask in the editor first.
                        s.catalog = None;
                        s.restore = None;
                        s.inspect_files = false;
                        s.contents = Default::default();
                        s.extra_open = true;
                        s.notice =
                            Some(Ok("已读取方案，请确认目录后扫描。不会自动授权分发。".into()));
                    }
                    Ok(None) => {}
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}

mod contents;
fn purpose(p: Preset) -> &'static str {
    match p {
        Preset::Share => "分享给朋友",
        Preset::Private => "换台电脑继续玩",
        Preset::Personal => "带走个人资料",
        Preset::Custom => "自己选内容",
    }
}

const PAGE: usize = 10;
impl Editor {
    fn pages(&self, n: usize, cx: &Context<Self>) -> Div {
        line()
            .child(
                Button::new("selection-prev")
                    .outline()
                    .label("上一页")
                    .disabled(self.page == 0)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.page = s.page.saturating_sub(1);
                        cx.notify()
                    })),
            )
            .child(muted(
                format!(
                    "{} / {} 页 · {n} 项",
                    self.page + 1,
                    n.div_ceil(PAGE).max(1)
                ),
                cx,
            ))
            .child(
                Button::new("selection-next")
                    .outline()
                    .label("下一页")
                    .disabled((self.page + 1) * PAGE >= n)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.page += 1;
                        cx.notify()
                    })),
            )
    }
    fn bulk(&mut self, paths: &[usize], on: bool, cx: &mut Context<Self>) {
        if self.review.is_some() || self.busy.is_some() {
            return;
        }
        let Some(c) = &self.catalog else { return };
        for idx in paths {
            let Some(i) = c.items.get(*idx) else { continue };
            if i.reason(self.plan.preset).is_some() {
                continue;
            }
            let p = &i.path;
            let changed = if on {
                self.plan.files.insert(p.clone())
            } else {
                self.plan.files.remove(p)
            };
            if changed {
                self.contents.change(i, on)
            }
        }
        self.page = 0;
        self.edit();
        cx.notify()
    }
    fn browser(&self, c: &Catalog, cx: &Context<Self>) -> Div {
        let frozen = self.review.is_some() || self.busy.is_some();
        let p = &self.plan;
        let mut groups = BTreeMap::new();
        let mut sections = BTreeMap::new();
        let mut rows = Vec::with_capacity(PAGE);
        let mut available = Vec::new();
        let mut total = 0;
        let mut matches = ylmcl_app::export_selection::path_filter(&p.filter);
        let mut selected = 0u64;
        let mut filtered = 0;
        for (idx, (i, on)) in c.selections(p).enumerate() {
            if on {
                selected += i.size
            }
            if (self.view == View::Selected && !on)
                || (self.view == View::Omitted && on)
                || (self.review.is_none()
                    && (p.origin.is_some_and(|o| o != i.origin) || !matches(i)))
            {
                continue;
            }
            filtered += 1;
            *groups.entry(i.group).or_insert(0usize) += 1;
            if self.group.is_some_and(|g| g != i.group) {
                continue;
            }
            if self.group.is_some() {
                *sections.entry(i.section.as_str()).or_insert(0usize) += 1;
            }
            if self.section.as_ref().is_some_and(|s| s != &i.section) {
                continue;
            }
            if self.review.is_none() && i.reason(p.preset).is_none() {
                available.push(idx);
            }
            if total >= self.page * PAGE && rows.len() < PAGE {
                rows.push((idx, i, on));
            }
            total += 1;
        }
        let mut d = div().flex().flex_col().gap_2();
        let mut tabs = line();
        for (v, label, n) in [
            (View::All, "全部", c.items.len()),
            (View::Selected, "已选", p.files.len()),
            (
                View::Omitted,
                "未收录",
                c.items.len().saturating_sub(p.files.len()),
            ),
        ] {
            tabs = tabs.child(
                Button::new(label)
                    .outline()
                    .selected(self.view == v)
                    .label(format!("{label} {n}"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.reset_view();
                        s.view = v;
                        cx.notify()
                    })),
            );
        }
        d = d.child(tabs.child(muted(format!("已选原始大小 {}", bytes(selected)), cx)));
        let mut group = line().child(
            Button::new("all-groups")
                .ghost()
                .label(format!("所有类别 {filtered}"))
                .selected(self.group.is_none())
                .on_click(cx.listener(|s, _, _, cx| {
                    s.group = None;
                    s.section = None;
                    s.section_page = 0;
                    s.page = 0;
                    cx.notify()
                })),
        );
        for (g, n) in groups {
            group = group.child(
                Button::new(g)
                    .ghost()
                    .label(format!("{g} {n}"))
                    .selected(self.group == Some(g))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.group = Some(g);
                        s.section = None;
                        s.section_page = 0;
                        s.page = 0;
                        cx.notify()
                    })),
            );
        }
        d = d.child(group);
        if self.group.is_some() {
            let mut kinds = line().child(
                Button::new("all-sections")
                    .outline()
                    .label("全部子类")
                    .selected(self.section.is_none())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.section = None;
                        s.section_page = 0;
                        s.page = 0;
                        cx.notify()
                    })),
            );
            for (idx, (name, n)) in sections
                .iter()
                .enumerate()
                .skip(self.section_page * 12)
                .take(12)
            {
                let name = (*name).to_string();
                kinds = kinds.child(
                    Button::new(("section", idx))
                        .outline()
                        .label(format!("{name} {n}"))
                        .selected(self.section.as_ref() == Some(&name))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.section = Some(name.clone());
                            s.page = 0;
                            cx.notify()
                        })),
                );
            }
            d = d.child(kinds);
            if sections.len() > 12 {
                let pages = sections.len().div_ceil(12);
                d = d.child(
                    line().child(
                        Button::new("next-sections")
                            .ghost()
                            .label(format!("切换子类页 {}/{}", self.section_page + 1, pages))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.section_page = (s.section_page + 1) % pages;
                                s.section = None;
                                s.page = 0;
                                cx.notify()
                            })),
                    ),
                );
            }
        }
        if self.review.is_none() {
            d = d.child(
                line()
                    .child(
                        Button::new("filter-options")
                            .outline()
                            .label("高级筛选")
                            .selected(self.advanced)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.advanced = !s.advanced;
                                cx.notify()
                            })),
                    )
                    .child(muted(
                        format!(
                            "{} · {}",
                            p.origin.map_or("所有来源", Origin::label),
                            if p.filter.is_empty() {
                                "无路径限制"
                            } else {
                                &p.filter
                            }
                        ),
                        cx,
                    )),
            );
            if self.advanced {
                let mut origins = line();
                for (idx, o) in [
                    None,
                    Some(Origin::Publisher),
                    Some(Origin::Added),
                    Some(Origin::Modified),
                    Some(Origin::Unknown),
                ]
                .into_iter()
                .enumerate()
                {
                    origins = origins.child(
                        Button::new(("origin", idx))
                            .ghost()
                            .label(o.map_or("所有来源", Origin::label))
                            .selected(p.origin == o)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.plan.origin = o;
                                s.reset_view();
                                cx.notify()
                            })),
                    );
                }
                d=d.child(origins).child(Input::new(&self.filter).id("export-filter").aria_label("筛选相对路径").disabled(frozen))
 .child(muted("空格组合条件，! 排除，支持前缀* 和 *.扩展名。筛选不改变勾选。修改仅表示与发行摘要不同，可能由游戏自动写入。",cx));
            }
            let available = Arc::new(available);
            let add = available.clone();
            d = d.child(
                line()
                    .child(
                        Button::new("select-filtered")
                            .outline()
                            .label(format!("勾选当前范围 {}", add.len()))
                            .disabled(frozen || add.is_empty())
                            .on_click(cx.listener(move |s, _, _, cx| s.bulk(&add, true, cx))),
                    )
                    .child(
                        Button::new("clear-filtered")
                            .ghost()
                            .label("取消当前范围")
                            .disabled(frozen || available.is_empty())
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.bulk(&available, false, cx)),
                            ),
                    )
                    .child(muted("操作包括其他页", cx)),
            );
        }
        if total == 0 {
            d = d.child(muted("当前范围没有内容。可切换到全部或清除筛选。", cx))
        }
        for (idx, i, on) in &rows {
            let blocked = i.reason(p.preset);
            let path = i.path.clone();
            let index = *idx;
            let why = blocked.unwrap_or(if *on { "已选" } else { "未勾选" });
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_2();
            if self.review.is_some() {
                row = row.child(div().text_sm().child(path));
            } else {
                row = row.child(
                    Checkbox::new(("export-file", *idx))
                        .checked(*on)
                        .disabled(frozen || blocked.is_some())
                        .label(path)
                        .on_click(cx.listener(move |s, on, _, cx| {
                            s.bulk(std::slice::from_ref(&index), *on, cx)
                        })),
                );
            }
            d = d.child(row.child(muted(
                format!(
                    "{} / {} · {} · {} · {why}",
                    i.group,
                    i.section,
                    i.origin.label(),
                    if i.directory {
                        "目录".into()
                    } else {
                        bytes(i.size)
                    }
                ),
                cx,
            )));
        }
        d.child(self.pages(total, cx))
    }
}
impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let mut d = section(cx);
        if let Some(status) = self.busy {
            d = d.child(muted(status, cx));
        }
        if let Some(msg) = &self.notice {
            d = d.child(match msg {
                Ok(m) => div()
                    .id("archive-notice")
                    .role(Role::Status)
                    .child(m.clone()),
                Err(e) => div()
                    .id("archive-error")
                    .role(Role::Alert)
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            });
        }
        if let Some(r) = &self.restore {
            let n = r.names().count();
            d=d.child(title(if r.legacy(){"旧版版本 ZIP"}else{"私人迁移 ZIP"})).child(muted(format!("共 {}。仅解包可信来源。选择父目录后会新建 Minecraft-资料，不会覆盖或启动游戏。",bytes(r.bytes())),cx))
 .child(line().child(Button::new("extract-data").primary().label("选择父目录并迁入…").disabled(busy).on_click(cx.listener(|s,_,_,cx|s.pick(Action::Extract,cx))))
 .child(Button::new("abort-restore").ghost().label("取消").disabled(busy).on_click(cx.listener(|s,_,_,cx|{s.restore=None;s.page=0;cx.notify()}))));
            for name in r.names().skip(self.page * PAGE).take(PAGE) {
                d = d.child(muted(name.to_owned(), cx))
            }
            return d.child(self.pages(n, cx));
        }
        if std::mem::take(&mut self.load_filter) {
            self.filter
                .update(cx, |i, cx| i.set_value(self.plan.filter.clone(), w, cx));
        }
        if let Some(r) = &self.review {
            d = d.child(title("确认导出范围")).child(muted(
                format!(
                    "{} · {} 项 · 约 {}，包含 {} 份说明文件。",
                    if r.sharing() {
                        "整合包 ZIP"
                    } else {
                        "私人备份 ZIP"
                    },
                    r.entries(),
                    bytes(r.bytes()),
                    r.headers().count()
                ),
                cx,
            ));
            if r.sharing() {
                d = d.child(
                    Checkbox::new("allow-share")
                        .checked(self.allowed)
                        .disabled(busy)
                        .label("我已核对配置隐私，并确认有权分发所选内容")
                        .on_click(cx.listener(|s, on, _, cx| {
                            s.allowed = *on;
                            cx.notify()
                        })),
                );
            } else {
                d = d.child(muted(
                    "私人备份可能包含个人设置和服务器地址，请勿公开分享。到新电脑后需要先准备对应的游戏版本。",
                    cx,
                ));
            }
            d = d.child(
                line()
                    .child(
                        Button::new("publish-selected")
                            .primary()
                            .label("确认导出 ZIP…")
                            .disabled(busy || r.sharing() && !self.allowed)
                            .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Publish, cx))),
                    )
                    .child(
                        Button::new("edit-selection")
                            .outline()
                            .label("返回选择")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.inspect_files = false;
                                s.edit();
                                s.reset_view();
                                cx.notify()
                            })),
                    ),
            );
        } else {
            if let Some(c) = &self.catalog {
                let share = self.plan.preset == Preset::Share;
                let desc = if share {
                    "朋友可直接导入整合包 ZIP。已排除个人世界、地图和服务器列表，分享前请检查配置里的私人信息。"
                } else {
                    "保存为私人备份。只带走所选资料，不包含启动器、Java 和游戏账号。"
                };
                let bar = crate::ui::toolbar()
                    .child(crate::ui::section(purpose(self.plan.preset)))
                    .child(div().flex_1())
                    .child(muted(
                        format!(
                            "已选 {} 项 · 约 {}",
                            self.plan.files.len(),
                            bytes(self.contents.selected_bytes)
                        ),
                        cx,
                    ))
                    .child(
                        Button::new("review-files")
                            .primary()
                            .label("预览导出")
                            .disabled(busy || self.plan.files.is_empty())
                            .on_click(cx.listener(|s, _, _, cx| s.preview(cx))),
                    );
                d = d
                    .child(
                        bar.id("export-summary")
                            .role(Role::Status)
                            .aria_label(format!("已选 {} 项", self.plan.files.len()))
                            .test_support(),
                    )
                    .child(crate::ui::note(desc, cx));
                if self.plan.files.is_empty() {
                    d = d.child(
                        crate::ui::note(
                            if share {
                                "没有可自动勾选的发行文件。请勾选你有权分享的内容。"
                            } else {
                                "请勾选下方需要的内容。"
                            },
                            cx,
                        )
                        .w_full(),
                    );
                }
                if !self.inspect_files {
                    d = d.child(self.overview(cx));
                    if self.contents.excluded > 0 {
                        d = d.child(crate::ui::note(
                            format!(
                                "另有 {} 项不参与本次选择。可在「逐个选文件」里查看原因。",
                                self.contents.excluded
                            ),
                            cx,
                        ));
                    }
                    if !c.warnings.is_empty() {
                        d = d.child(crate::ui::note(
                            format!("扫描有 {} 条提示，详见逐个选文件。", c.warnings.len()),
                            cx,
                        ));
                    }
                }
            } else if !self.extra_open && !busy {
                d = d.child(
                    Button::new("read-plan-roots")
                        .outline()
                        .label("重新读取文件")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.scan(Some(s.plan.preset), BTreeSet::new(), cx)
                        })),
                );
            }
            let mut tools = line().child(
                Button::new("load-selection")
                    .outline()
                    .label("读取方案…")
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Load, cx))),
            );
            if self.catalog.is_some() {
                tools = tools
                    .child(
                        Button::new("save-selection")
                            .outline()
                            .label("保存方案…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Save, cx))),
                    )
                    .child(
                        Button::new("refresh-files")
                            .outline()
                            .label("重新扫描")
                            .disabled(busy)
                            .on_click(
                                cx.listener(|s, _, _, cx| s.scan(None, s.plan.extra.clone(), cx)),
                            ),
                    )
                    .child(
                        Button::new("extra-folders")
                            .outline()
                            .label("额外资料目录")
                            .selected(self.extra_open)
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.extra_open = !s.extra_open;
                                cx.notify()
                            })),
                    );
            } else if self.extra_open {
                d = d.child(muted(
                    format!(
                        "{} · 方案指定 {} 项 · 额外目录：{}",
                        self.plan.preset.label(),
                        self.plan.files.len(),
                        self.plan
                            .extra
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ),
                    cx,
                ));
                tools = tools.child(
                    Button::new("read-plan-roots")
                        .outline()
                        .label("按方案扫描")
                        .disabled(busy)
                        .on_click(
                            cx.listener(|s, _, _, cx| s.scan(None, s.plan.extra.clone(), cx)),
                        ),
                );
            }
            if self.catalog.is_none() || self.inspect_files {
                d = d.child(tools);
            }
            if let Some(c) = &self.catalog
                && self.inspect_files
            {
                for warning in &c.warnings {
                    d = d.child(muted(warning.clone(), cx))
                }
                if self.extra_open {
                    d=d.child(muted("仅扫描明确选择的实例内顶层目录。展开后请在额外资料中勾选所需文件，额外资料仅用于私人迁移。",cx));
                    if c.extra.is_empty() {
                        d = d.child(muted("当前实例没有其他可展开目录。", cx));
                    }
                    let mut extra = line();
                    for (idx, name) in c.extra.iter().enumerate() {
                        let n = name.clone();
                        extra = extra.child(
                            Checkbox::new(("extra", idx))
                                .label(name.clone())
                                .checked(self.plan.extra.contains(name))
                                .disabled(busy || self.plan.preset == Preset::Share)
                                .on_click(cx.listener(move |s, on, _, cx| {
                                    let mut roots = s.plan.extra.clone();
                                    if *on {
                                        roots.insert(n.clone());
                                    } else {
                                        roots.remove(&n);
                                    }
                                    s.scan(None, roots, cx)
                                })),
                        );
                    }
                    d = d.child(extra);
                }
            }
        }
        if let Some(c) = &self.catalog {
            if self.review.is_some() && !self.inspect_files {
                d = d.child(self.overview(cx));
            }
            let label = match (self.inspect_files, self.review.is_some()) {
                (true, _) => "按类别查看",
                (false, true) => "查看文件清单",
                _ => "逐个选文件",
            };
            let mut lower = line().child(
                Button::new("inspect-export-files")
                    .outline()
                    .label(label)
                    .icon(crate::ui::icon(if self.inspect_files {
                        assets::IconName::ArrowLeft
                    } else {
                        assets::IconName::FolderSearch
                    }))
                    .disabled(busy)
                    .on_click(cx.listener(|e, _, _, cx| {
                        e.inspect_files = !e.inspect_files;
                        e.reset_view();
                        if e.review.is_some() {
                            e.view = View::Selected;
                        }
                        cx.notify()
                    })),
            );
            if self.review.is_none() && !self.inspect_files {
                lower = lower
                    .child(
                        Button::new("save-group-selection")
                            .outline()
                            .label("保存勾选方案…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Save, cx))),
                    )
                    .child(
                        Button::new("refresh-groups")
                            .outline()
                            .label("刷新文件")
                            .disabled(busy)
                            .on_click(
                                cx.listener(|s, _, _, cx| s.scan(None, s.plan.extra.clone(), cx)),
                            ),
                    );
            }
            if self.inspect_files {
                d = d.child(lower).child(self.browser(c, cx));
            } else {
                d = d.child(lower);
            }
        }
        d
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{AppService, Arc, BTreeSet, Editor, FileWork, Preset, checklist};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{fs, time::Duration};
    #[gpui_kit::test]
    async fn selection_requires_disclosure_and_restores_a_saved_plan(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let service = Arc::new(
            AppService::new(ylmcl_app::AppConfig {
                data_dir: Some(dir.path().join("profile")),
                ..Default::default()
            })
            .unwrap(),
        );
        let id = service
            .create_instance(ylmcl_contract::CreateInstanceRequest::new("QA", "1.20.1"))
            .unwrap()
            .id;
        let root = service.instance_directories(&id).unwrap().writable_dir;
        fs::create_dir_all(root.join("config")).unwrap();
        fs::write(root.join("config/example.cfg"), "private choice").unwrap();
        fs::write(root.join("servers.dat"), "not shared").unwrap();
        fs::write(root.join("config/unselected.cfg"), "leave out").unwrap();
        cx.update(gpui_kit::init);
        let mut editor = None;
        let window = cx.open_window(size(px(1100.), px(1150.)), |w, cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            let e = cx.new(|cx| {
                let mut e = Editor::new(
                    checklist::Target {
                        id,
                        name: None,
                        directory: dir.path().into(),
                        service,
                        files,
                    },
                    w,
                    cx,
                );
                e.preset(Preset::Share, w, cx);
                e
            });
            editor = Some(e.clone());
            Root::new(e, w, cx)
        });
        let e = editor.unwrap();
        let wait = Duration::from_secs(6);
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("inspect-export-files").is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            assert!(w.try_find("select-filtered").is_none());
            assert!(w.try_find("include-服务器列表").is_none());
            w.click("include-配置", cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |_, cx| {
            e.read(cx).plan.files.len() == 2
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("include-配置", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |_, cx| {
            e.read(cx).plan.files.is_empty()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click("inspect-export-files", cx)
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| w.click("filter-options", cx))
            .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.click("export-filter", cx);
            w.input("*.cfg !unselected", cx)
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |_, cx| {
            e.read(cx).plan.filter == "*.cfg !unselected"
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("select-filtered", cx))
            .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            assert_eq!(
                e.read(cx).plan.files,
                BTreeSet::from(["config/example.cfg".to_string()])
            );
            w.click("save-selection", cx);
        })
        .unwrap();
        let plan = dir.path().join("test.json");
        cx.simulate_new_path_selection(|_| Some(plan.clone()));
        cx.wait_for(window.into(), wait, |_, cx| {
            plan.exists() && e.read(cx).busy.is_none()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("load-selection", cx))
            .unwrap();
        cx.simulate_path_prompt_response(|_| Some(vec![plan.clone()]));
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("read-plan-roots").is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("read-plan-roots", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("review-files").is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("review-files", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("allow-share").is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            assert_eq!(w.find("publish-selected").disabled(), Some(true));
            w.click("allow-share", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| w.click("publish-selected", cx))
            .unwrap();
        let out = dir.path().join("pack.zip");
        cx.simulate_new_path_selection(|_| Some(out.clone()));
        cx.wait_for(window.into(), wait, |_, cx| {
            out.exists() && e.read(cx).busy.is_none()
        })
        .await;
        let contents = fs::read(out).unwrap();
        assert!(contents.windows(11).any(|s| s == b"example.cfg"));
        assert!(!contents.windows(11).any(|s| s == b"servers.dat"));
        assert!(!contents.windows(14).any(|s| s == b"unselected.cfg"));
    }
}
