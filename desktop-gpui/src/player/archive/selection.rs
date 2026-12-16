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
        let active = self.editor.is_some();
        let select = Button::new("export-select")
            .primary()
            .label(if active {
                "返回快捷导出"
            } else {
                "按内容导出…"
            })
            .on_click(cx.listener(|s, _, w, cx| {
                if s.editor.take().is_none() {
                    s.open_selection(w, cx);
                }
                cx.notify()
            }));
        let public = Button::new("export-public")
            .outline()
            .label("公开引用清单…")
            .on_click(cx.listener(|s, _, w, cx| {
                checklist::open(s.target(cx), checklist::Purpose::Recipe, w, cx);
            }));
        let restore = Button::new("restore-archive")
            .outline()
            .label("迁入资料 ZIP…")
            .on_click(cx.listener(|s, _, w, cx| {
                let editor = s.open_selection(w, cx);
                editor.update(cx, |e, cx| e.pick(Action::Restore, cx));
                cx.notify();
            }));
        let select = select
            .when(active, |b| b.ghost())
            .icon(crate::ui::icon(if active {
                assets::IconName::ArrowLeft
            } else {
                assets::IconName::Package
            }))
            .tooltip("按类别、来源和文件挑选内容。可以先预览，再决定是否写入");
        let public = public
            .icon(crate::ui::icon(assets::IconName::FileText))
            .tooltip("只分享已核对过来源的下载引用，不会打包游戏文件或个人存档");
        let restore = restore
            .icon(crate::ui::icon(assets::IconName::FolderInput))
            .tooltip("先预览 ZIP，确认后解到新目录，不覆盖原实例");
        if active {
            return crate::ui::toolbar()
                .child(select)
                .child(line().child(public).child(restore));
        }
        crate::ui::panel(cx).gap_2()
            .child(crate::ui::row().child(crate::ui::section("选择要带走的内容"))
                .child(crate::ui::explain("export-guide","分享与迁移",
                    "给朋友分享配置时，只选必要文件或使用公开下载引用。",
                    "私人迁移包可能含地址和个人配置，请妥善保管。完整的世界历史需在历史库中单独迁出。",cx)))
            .child(muted("给朋友做整合包，或只挑一部分资料留给自己。只想分享下载来源时，选择公开引用清单。",cx))
            .child(line().child(select).child(public).child(div().flex_1()).child(restore))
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
        self.busy = Some("正在核对文件和来源…");
        let t = self.target.clone();
        let requested = extra.clone();
        let task = t.files.run(move || {
            t.service
                .export_catalog(&t.id, &requested)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match r {
                    Err(e) => s.notice = Some(Err(e)),
                    Ok(c) => {
                        let mut p = if let Some(preset) = preset {
                            Plan::new(&c, preset)
                        } else {
                            s.plan.clone()
                        };
                        p.extra = extra;
                        let old = p.files.len();
                        let mut allowed = BTreeSet::new();
                        for i in &c.items {
                            if i.reason(p.preset).is_none() {
                                allowed.insert(i.path.as_str());
                            }
                        }
                        p.files.retain(|name| allowed.contains(name.as_str()));
                        if old != p.files.len() {
                            s.notice = Some(Ok(format!(
                                "已移除 {} 个缺失或不允许的选择。",
                                old - p.files.len()
                            )))
                        }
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
        if let Some(c) = &self.catalog {
            self.plan = Plan::new(c, p);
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
        let plan = self.plan.clone();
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
                        if plan.preset == Preset::Share {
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
                                    plan.save(&path).map_err(|e| e.message)?;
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
            if on {
                self.plan.files.insert(p.clone());
            } else {
                self.plan.files.remove(p);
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
        let mut rows = vec![];
        let mut selected = 0u64;
        let mut filtered = 0;
        for (idx, i) in c.items.iter().enumerate() {
            let on = p.files.contains(&i.path);
            if on {
                selected += i.size
            }
            if (self.view == View::Selected && !on)
                || (self.view == View::Omitted && on)
                || (self.review.is_none()
                    && (p.origin.is_some_and(|o| o != i.origin)
                        || (!p.filter.is_empty() && !i.matches(&p.filter))))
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
            rows.push((idx, i, on));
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
            let available: Arc<Vec<_>> = Arc::new(
                rows.iter()
                    .filter(|(_, i, _)| i.reason(p.preset).is_none())
                    .map(|(idx, _, _)| *idx)
                    .collect(),
            );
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
        if rows.is_empty() {
            d = d.child(muted("当前范围没有内容。可切换到全部或清除筛选。", cx))
        }
        for (idx, i, on) in rows.iter().skip(self.page * PAGE).take(PAGE) {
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
                        .label(path.clone())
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
        d.child(self.pages(rows.len(), cx))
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
                    "{} · {} 项 · 约 {}（另有 ZIP 目录开销） · 自动写入 {}",
                    if r.sharing() {
                        "Prism ZIP"
                    } else {
                        "私人 ZIP"
                    },
                    r.entries(),
                    bytes(r.bytes()),
                    r.headers().collect::<Vec<_>>().join("、")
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
                    "可能包含存档、地址和个人配置，仅限私人迁移。部分选择不保证游戏可用。",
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
                                s.edit();
                                s.reset_view();
                                cx.notify()
                            })),
                    ),
            );
        } else {
            let beginner = self.catalog.is_none() && !self.extra_open;
            let mut presets = if beginner {
                crate::ui::column().gap_2()
            } else {
                line()
            };
            for (idx, p) in [
                Preset::Share,
                Preset::Private,
                Preset::Personal,
                Preset::Custom,
            ]
            .into_iter()
            .enumerate()
            {
                let (glyph, detail) = match p {
                    Preset::Share => (
                        assets::IconName::Package,
                        "给朋友安装。只预选有发行证据的常用内容，分享前仍需核对许可。",
                    ),
                    Preset::Private => (
                        assets::IconName::HardDrive,
                        "换台电脑继续玩。包含常见游戏资料，可能含有私人配置。",
                    ),
                    Preset::Personal => (
                        assets::IconName::UserRound,
                        "只带走存档、设置和自己的改动，预览时可以继续调整。",
                    ),
                    Preset::Custom => (
                        assets::IconName::SlidersHorizontal,
                        "从空白开始，自己挑选需要的文件和目录。",
                    ),
                };
                presets = presets.child(
                    Button::new(("preset", idx))
                        .outline()
                        .accessibility_label(p.label())
                        .tooltip(detail)
                        .when(!beginner, |b| b.label(p.label()))
                        .when(beginner, |b| {
                            b.w_full().h(px(62.)).px_4().child(
                                crate::ui::row()
                                    .w_full()
                                    .gap_4()
                                    .child(crate::ui::icon(glyph).text_color(cx.theme().primary))
                                    .child(
                                        div()
                                            .w(px(114.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(p.label()),
                                    )
                                    .child(crate::ui::note(detail, cx).flex_1().truncate())
                                    .child(crate::ui::icon(assets::IconName::ChevronRight)),
                            )
                        })
                        .selected(self.catalog.is_some() && self.plan.preset == p)
                        .disabled(busy)
                        .on_click(cx.listener(move |s, _, w, cx| s.preset(p, w, cx))),
                );
            }
            d = d.child(title("按用途选择内容")).child(presets);
            if !beginner {
                d = d.child(muted(
                    "切换预设会重置勾选。公开分享前请核对许可和隐私。",
                    cx,
                ));
            }
            let mut tools = line().child(
                Button::new("load-selection")
                    .ghost()
                    .label("读取方案…")
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Load, cx))),
            );
            if self.catalog.is_some() {
                tools = tools
                    .child(
                        Button::new("save-selection")
                            .ghost()
                            .label("保存方案…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.pick(Action::Save, cx))),
                    )
                    .child(
                        Button::new("refresh-files")
                            .ghost()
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
                    )
                    .child(
                        Button::new("review-files")
                            .primary()
                            .label("预览导出")
                            .disabled(busy || self.plan.files.is_empty())
                            .on_click(cx.listener(|s, _, _, cx| s.preview(cx))),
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
            d = d.child(tools);
            if let Some(c) = &self.catalog {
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
            d = d.child(self.browser(c, cx))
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
            w.try_find("select-filtered").is_some()
        })
        .await;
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
