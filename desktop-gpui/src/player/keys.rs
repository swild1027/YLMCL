//! A single opt-in panel for both an installation receipt and a library game.
use crate::{
    Desktop,
    picker::{self, Choice, Confirm, Field, Picker},
    ui,
};
use gpui_kit::{
    assets::IconName as Glyph,
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        dialog::DialogEntrance,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio::runtime::Handle;
use ylmcl_app::{
    AppService,
    keys::{Review, Undo},
};

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Choose,
    Review,
    Undo,
    Done,
}
struct Panel {
    app: Arc<AppService>,
    rt: Handle,
    to: String,
    title: String,
    source: Picker,
    _pick: Subscription,
    empty: bool,
    remembered: Option<String>,
    review: Option<Arc<Review>>,
    undo: Option<Arc<Undo>>,
    chosen: BTreeSet<usize>,
    suggested: BTreeSet<usize>,
    risks: BTreeMap<usize, String>,
    group: Option<&'static str>,
    page: usize,
    show_skipped: bool,
    step: Step,
    busy: bool,
    message: Option<String>,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl Desktop {
    pub(crate) fn inherit_keys(&self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(shelf) = self.shelf.as_ref() else {
            return;
        };
        let Some(game) = shelf.rows.iter().find(|r| r.instance.id == id) else {
            return;
        };
        let title = format!(
            "{}　{}",
            game.display_name(),
            game.instance.game_version().unwrap_or_default()
        );
        let choices: Vec<_> = shelf
            .rows
            .iter()
            .filter(|r| r.instance.id != id)
            .map(|r| {
                Choice::new(
                    &r.instance.id,
                    format!(
                        "{}  {}",
                        r.display_name(),
                        r.instance.game_version().unwrap_or_default()
                    ),
                    super::subtitle(&r.instance),
                )
            })
            .collect();
        let empty = choices.is_empty();
        let source = picker::new(w, cx);
        let window = w.window_handle();
        let panel = cx.new(|cx: &mut Context<Panel>| {
            let pick = cx.subscribe(&source, |s, _, e: &Confirm, cx| {
                if !s.busy && s.step == Step::Choose {
                    s.compare(e.0.clone(), cx)
                }
            });
            let mut panel = Panel {
                app: self.service.clone(),
                rt: self.runtime.clone(),
                to: id.into(),
                title,
                source,
                _pick: pick,
                review: None,
                undo: None,
                chosen: Default::default(),
                suggested: Default::default(),
                risks: Default::default(),
                group: None,
                page: 0,
                empty,
                remembered: None,
                show_skipped: false,
                step: Step::Choose,
                busy: false,
                error: None,
                message: None,
                scroll: ScrollHandle::new(),
            };
            panel.load_previous(choices, window, cx);
            panel
        });
        w.open_dialog(cx, move |dlg, w, cx| {
            let idle = !panel.read(cx).busy || panel.read(cx).step == Step::Choose;
            dlg.centered()
                .title("继承游戏设置")
                .entrance(DialogEntrance::FadeSlide)
                .w((w.viewport_size().width - px(40.)).min(px(704.)))
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(panel.clone())
        })
    }
}
impl Panel {
    fn top(&mut self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    fn load_previous(
        &mut self,
        choices: Vec<Choice>,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let app = self.app.clone();
        let id = self.to.clone();
        let work = self
            .rt
            .spawn_blocking(move || (app.key_undo(&id), app.key_source(&id)));
        self.busy = true;
        cx.spawn(async move |v, cx| {
            let result = work.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = v.update(cx, |s, cx| {
                    s.busy = false;
                    if let Ok((undo, prior)) = result {
                        s.undo = undo.ok().flatten().map(Arc::new);
                        s.remembered = prior.ok().flatten();
                    }
                    let saved = s
                        .remembered
                        .clone()
                        .filter(|id| choices.iter().any(|c| &c.value == id));
                    picker::sync(&s.source, choices, saved.as_ref(), w, cx);
                    if let Some(id) = saved {
                        s.compare(id, cx)
                    }
                    cx.notify()
                });
            });
        })
        .detach();
    }
    fn remember(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let app = self.app.clone();
        let to = self.to.clone();
        let next = self
            .source
            .read(cx)
            .selected()
            .map(|c| c.value.clone())
            .filter(|id| Some(id) != self.remembered.as_ref());
        self.busy = true;
        let work = self
            .rt
            .spawn_blocking(move || app.remember_key_source(&to, next.as_deref()).map(|_| next));
        cx.spawn(async move |v, cx| {
            let saved = work.await;
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match saved.map_err(|e| e.to_string()).and_then(|v| v) {
                    Ok(id) => s.remembered = id,
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn compare(&mut self, id: String, cx: &mut Context<Self>) {
        self.busy = true;
        self.review = None;
        self.error = None;
        self.group = None;
        self.chosen.clear();
        self.show_skipped = false;
        self.risks.clear();
        self.top();
        let app = self.app.clone();
        let to = self.to.clone();
        let work = self.rt.spawn_blocking(move || {
            let r = app.preview_keys(&id, &to)?;
            let selected = r.suggested();
            Ok::<_, String>((r, selected))
        });
        cx.spawn(async move |v, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((r, chosen)) => {
                        s.suggested = chosen.clone();
                        s.chosen = chosen;
                        if r.rows().len() <= 6 {
                            s.group = r.rows().first().map(|v| v.group());
                        }
                        s.page = 0;
                        s.review = Some(Arc::new(r));
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn update_risks(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &self.review {
            self.risks = r.conflicts(&self.chosen);
        }
        cx.notify()
    }
    fn commit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let app = self.app.clone();
        let target = self.to.clone();
        let work = match self.step {
            Step::Review => {
                let Some(review) = self.review.clone() else {
                    return;
                };
                let chosen = self.chosen.clone();
                self.rt.spawn_blocking(move || {
                    app.apply_keys(&review, &chosen, true)?;
                    Ok::<_, String>((
                        format!("已继承 {} 项快捷键", chosen.len()),
                        app.key_undo(&target).ok().flatten(),
                    ))
                })
            }
            Step::Undo => {
                let Some(undo) = self.undo.clone() else {
                    return;
                };
                self.rt.spawn_blocking(move || {
                    app.undo_keys(&undo)?;
                    Ok(("已恢复继承前的键位".into(), None))
                })
            }
            _ => return,
        };
        self.busy = true;
        self.error = None;
        cx.spawn(async move |v, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                s.top();
                match result {
                    Ok((message, undo)) => {
                        s.review = None;
                        s.step = Step::Done;
                        s.undo = undo.map(Arc::new);
                        s.message = Some(message);
                    }
                    Err(error) => {
                        s.error = Some(error);
                        s.chosen.clear();
                        s.risks.clear();
                        s.suggested.clear();
                        s.message = None;
                        s.review = None;
                        s.step = Step::Choose;
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn line(&self, ix: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let row = &self.review.as_ref().unwrap().rows()[ix];
        let hover = t.accent.opacity(0.42);
        let checked = self.chosen.contains(&ix);
        let label = row.label();
        let detail = self.risks.get(&ix).map(String::as_str).or(row
            .reason
            .filter(|s| *s != "目标键位没有可靠默认值或已更改"));
        ui::row()
            .w_full()
            .py_2()
            .border_t_1()
            .border_color(t.border.opacity(0.62))
            .when(self.step == Step::Choose, |r| {
                r.child(
                    Checkbox::new(("key-item", ix))
                        .checked(checked)
                        .on_click(cx.listener(move |s, on, _, cx| {
                            cx.stop_propagation();
                            if *on {
                                s.chosen.insert(ix);
                            } else {
                                s.chosen.remove(&ix);
                            }
                            s.update_risks(cx);
                        })),
                )
            })
            .child(
                ui::column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .when_some(detail, |d, msg| {
                        d.child(
                            ui::note(msg.to_owned(), cx)
                                .text_color(if self.risks.contains_key(&ix) {
                                    crate::transfers::waiting_ink(cx)
                                } else {
                                    t.muted_foreground
                                })
                                .truncate(),
                        )
                    }),
            )
            .child(ui::note(row.was.clone(), cx).max_w(px(165.)).truncate())
            .child(ui::icon(Glyph::ArrowRight).text_color(t.muted_foreground))
            .child(
                div()
                    .max_w(px(176.))
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if checked { t.primary } else { t.foreground })
                    .child(row.now.clone()),
            )
            .id(("key-line", ix))
            .when(self.step == Step::Choose, |el| {
                el.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.chosen.remove(&ix) {
                            s.chosen.insert(ix);
                        }
                        s.update_risks(cx)
                    }))
            })
            .test_support()
            .role(Role::Label)
            .aria_label(format!("{}　{} → {}　{}", row.identifier(), row.was, row.now, detail.unwrap_or_default()))
            .tooltip({
                let msg = format!(
                    "{}\n{} → {}{}",
                    row.identifier(),
                    row.was,
                    row.now,
                    detail.map(|v| format!("\n{v}")).unwrap_or_default()
                );
                move |w, cx| gpui_kit::component::tooltip::Tooltip::new(msg.clone()).build(w, cx)
            })
    }

    fn groups(&self, r: &Review, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let editing = self.step == Step::Choose;
        let mut body = ui::column().gap_2();
        let mut first = 0;
        let mut reviewed = 0;
        const PAGE: usize = 24;
        if !editing && self.chosen.len() > PAGE {
            let pages = self.chosen.len().div_ceil(PAGE);
            body = body.child(
                ui::row()
                    .justify_end()
                    .child(
                        Button::new("review-prev")
                            .outline()
                            .label("上一页")
                            .disabled(self.page == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = s.page.saturating_sub(1);
                                s.top();
                                cx.notify()
                            })),
                    )
                    .child(ui::note(format!("{} / {pages}", self.page + 1), cx))
                    .child(
                        Button::new("review-next")
                            .outline()
                            .label("下一页")
                            .disabled(self.page + 1 >= pages)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page += 1;
                                s.top();
                                cx.notify()
                            })),
                    ),
            );
        }
        while first < r.rows().len() {
            let group = r.rows()[first].group();
            let len = r.rows()[first..]
                .iter()
                .take_while(|x| x.group() == group)
                .count();
            let range = first..first + len;
            let picked = range.clone().filter(|i| self.chosen.contains(i)).count();
            let start = first;
            first += len;
            let offset = reviewed;
            reviewed += picked;
            if !editing
                && (picked == 0 || reviewed <= self.page * PAGE || offset >= (self.page + 1) * PAGE)
            {
                continue;
            }
            let conflicts = range.clone().filter(|i| self.risks.contains_key(i)).count();
            let expanded = !editing || self.group == Some(group);
            let mut section = ui::column()
                .rounded(px(10.))
                .border_1()
                .border_color(t.border)
                .px_3()
                .py_1();
            if editing {
                section = section.child(
                    ui::row()
                        .child(
                            Checkbox::new(("key-group", start))
                                .indeterminate(picked > 0 && picked < len)
                                .checked(picked == len)
                                .on_click(cx.listener(move |s, on, _, cx| {
                                    for i in start..start + len {
                                        if *on {
                                            s.chosen.insert(i);
                                        } else {
                                            s.chosen.remove(&i);
                                        }
                                    }
                                    s.update_risks(cx);
                                })),
                        )
                        .child(
                            Button::new(("key-open", start))
                                .ghost()
                                .flex_1()
                                .h(px(37.))
                                .accessibility_label(group)
                                .aria_expanded(expanded)
                                .child(
                                    ui::row()
                                        .w_full()
                                        .child(
                                            div()
                                                .flex_1()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(group),
                                        )
                                        .when(conflicts > 0, |r| {
                                            r.child(
                                                div()
                                                    .text_sm()
                                                    .text_color(crate::transfers::waiting_ink(cx))
                                                    .child(format!("{conflicts} 项可能重叠")),
                                            )
                                        })
                                        .child(ui::note(format!("{picked} / {len}"), cx))
                                        .child(ui::icon(if expanded {
                                            Glyph::ChevronDown
                                        } else {
                                            Glyph::ChevronRight
                                        })),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.page = 0;
                                    s.group = (!expanded).then_some(group);
                                    cx.notify()
                                })),
                        ),
                );
            } else {
                section = section.child(ui::section(group).py_2());
            }
            if expanded {
                let page = if editing { self.page } else { 0 };
                let pages = len.div_ceil(8);
                if editing && pages > 1 {
                    section = section.child(
                        ui::row()
                            .justify_end()
                            .child(
                                Button::new("key-prev")
                                    .outline()
                                    .label("上一页")
                                    .disabled(page == 0)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.page = s.page.saturating_sub(1);
                                        cx.notify()
                                    })),
                            )
                            .child(ui::note(format!("{} / {pages}", page + 1), cx))
                            .child(
                                Button::new("key-next")
                                    .outline()
                                    .label("下一页")
                                    .disabled(page + 1 >= pages)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.page += 1;
                                        cx.notify()
                                    })),
                            ),
                    );
                }
                if editing {
                    for ix in range.skip(page * 8).take(8) {
                        section = section.child(self.line(ix, cx));
                    }
                } else {
                    for (i, ix) in range.filter(|i| self.chosen.contains(i)).enumerate() {
                        if (offset + i) / PAGE == self.page {
                            section = section.child(self.line(ix, cx));
                        }
                    }
                }
            }
            body = body.child(section);
        }
        body
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let mut body = ui::column().gap_3();
        let mut footer = ui::row().w_full().flex_wrap().justify_end();
        let target = ui::column()
            .gap_1()
            .flex_1()
            .min_w_0()
            .child(ui::note("应用到", cx))
            .child(
                div().h(px(34.)).flex().items_center().child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.title.clone()),
                ),
            );
        if self.step == Step::Choose && !self.empty {
            body = body.child(
                ui::row()
                    .gap_4()
                    .items_end()
                    .child(
                        ui::column()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(ui::note("从哪份游戏继承", cx))
                            .child(
                                Field::new(&self.source)
                                    .accessibility_label("来源游戏")
                                    .placeholder("选择来源游戏…")
                                    .disabled(self.busy),
                            ),
                    )
                    .child(ui::icon(Glyph::ArrowRight).text_color(t.primary).mb_2())
                    .child(target),
            );
        } else {
            body = body.child(ui::note(format!("目标游戏　{}", self.title), cx).truncate());
        }
        if let Some(error) = &self.error {
            body = body.child(ui::message(error.clone(), true, cx));
        }
        let close = Button::new("keys-close")
            .outline()
            .disabled(self.busy)
            .label(if self.step == Step::Done {
                "完成"
            } else {
                "关闭"
            })
            .on_click(|_, w, cx| w.close_dialog(cx));
        if matches!(self.step, Step::Choose | Step::Done) && self.undo.is_some() {
            footer = footer.child(
                Button::new("keys-undo")
                    .ghost()
                    .label("撤销上次继承")
                    .icon(ui::icon(Glyph::RotateCcw))
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.error = None;
                        s.step = Step::Undo;
                        s.top();
                        cx.notify()
                    })),
            );
        }
        footer = footer.child(div().flex_1());
        let n = self.chosen.len();
        match self.step {
            Step::Choose => {
                if self.busy {
                    body = body.child(ui::note("正在核对游戏目录、模组和快捷键…", cx));
                } else if self.empty {
                    body = body.child(ui::note(
                        "游戏库里还没有其他游戏。接入或安装另一份游戏后，就可以从它继承快捷键。",
                        cx,
                    ));
                } else if let Some(r) = &self.review {
                    if r.rows().is_empty() {
                        let msg = if r.initialize() {
                            "先让游戏生成设置"
                        } else if r.same() > 0 {
                            "可识别的快捷键已经相同"
                        } else {
                            "暂时没有可以直接继承的快捷键"
                        };
                        body = body.child(ui::section(msg));
                    } else {
                        body = body.child(
                            ui::toolbar()
                                .child(ui::section(format!(
                                    "快捷键　已选 {n} / {}",
                                    r.rows().len()
                                )))
                                .child(
                                    ui::row()
                                        .child(
                                            Button::new("keys-suggest")
                                                .ghost()
                                                .label("恢复建议").tooltip("仅预选符合已知默认值且未发现冲突的目标按键。不确定的项目留给你选择。")
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.chosen.clone_from(&s.suggested);
                                                    s.update_risks(cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("keys-all")
                                                .outline()
                                                .label(if n == r.rows().len() {
                                                    "清空选择"
                                                } else {
                                                    "全选差异"
                                                })
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    let len =
                                                        s.review.as_ref().unwrap().rows().len();
                                                    if s.chosen.len() == len {
                                                        s.chosen.clear()
                                                    } else {
                                                        s.chosen.extend(0..len)
                                                    }
                                                    s.update_risks(cx)
                                                })),
                                        ),
                                ),
                        );
                        body=body.child(ui::note("展开分组查看「当前 → 继承后」。仅替换按键，保留目标游戏的触发规则和功能开关。",cx))
                            .child(self.groups(r,cx));
                    }
                    if !r.initialize() {
                        body = body.child(ui::note(
                            format!(
                                "相同 {} 项　保留目标独有 {} 项　无法匹配或转换 {} 项",
                                r.same(),
                                r.retained(),
                                r.skipped()
                            ),
                            cx,
                        ));
                    }
                    if r.skipped() > 0 && !r.initialize() {
                        body = body.child(
                            Button::new("keys-skipped")
                                .outline()
                                .icon(ui::icon(if self.show_skipped {
                                    Glyph::ChevronDown
                                } else {
                                    Glyph::ChevronRight
                                }))
                                .label(format!("跳过了哪些按键（{}）", r.skipped()))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.show_skipped = !s.show_skipped;
                                    cx.notify()
                                })),
                        );
                        if self.show_skipped {
                            body = body.children(
                                r.omitted()
                                    .iter()
                                    .take(20)
                                    .map(|note| ui::note(note.clone(), cx)),
                            );
                            if r.skipped() > 20 {
                                body = body.child(ui::note(
                                    format!("另有 {} 项未展示", r.skipped() - 20),
                                    cx,
                                ));
                            }
                        }
                    }
                    for s in r.notes() {
                        body = body.child(ui::note(s.clone(), cx));
                    }
                } else if self.error.is_none() {
                    body=body.child(ui::panel(cx).gap_2()
                        .child(ui::row().child(ui::icon(Glyph::Gamepad2).text_color(t.primary)).child(ui::section("沿用熟悉的快捷键")))
                        .child(ui::note("比较 Minecraft 标准按键与投影、Tweakeroo 等模组的快捷键。先看差异，再决定带过来哪些。",cx))
                        .child(ui::note("不改来源游戏，不复制整个配置文件。新游戏请先启动一次并正常退出。",cx)));
                }
                if !self.risks.is_empty() {
                    footer = footer.child(
                        div()
                            .text_sm()
                            .text_color(crate::transfers::waiting_ink(cx))
                            .child(format!("{} 项可能重叠", self.risks.len())),
                    );
                }
                let selected = self.source.read(cx).selected();
                if !self.busy
                    && self.error.is_none()
                    && (self.remembered.is_some()
                        || selected.is_some()
                            && self.review.as_ref().is_some_and(|r| !r.notes().is_empty()))
                {
                    let saved = self.remembered.is_some()
                        && (selected.is_none()
                            || selected.map(|c| &c.value) == self.remembered.as_ref());
                    body = body.child(
                        ui::toolbar()
                            .child(ui::note(
                                if saved {
                                    "已记住来源。下次打开将重新比较，不会自动写入。"
                                } else {
                                    "先记住来源，退出游戏后再回来核对。"
                                },
                                cx,
                            ))
                            .child(
                                Button::new("keys-remember")
                                    .outline()
                                    .label(if saved {
                                        "忘记来源"
                                    } else {
                                        "记住来源"
                                    })
                                    .on_click(cx.listener(|s, _, _, cx| s.remember(cx))),
                            ),
                    );
                }
                if self.error.is_some() && selected.is_some() {
                    footer = footer.child(
                        Button::new("keys-refresh")
                            .outline()
                            .label("重新比较")
                            .on_click(cx.listener(|s, _, _, cx| {
                                let id = s.source.read(cx).selected().map(|c| c.value.clone());
                                if let Some(id) = id {
                                    s.compare(id, cx)
                                }
                            })),
                    );
                }
                footer = footer.child(close);
                if self.review.as_ref().is_some_and(|r| !r.rows().is_empty()) {
                    footer = footer.child(
                        Button::new("keys-review")
                            .primary()
                            .label("核对选择")
                            .disabled(self.busy || self.review.is_none() || n == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = 0;
                                s.step = Step::Review;
                                s.top();
                                cx.notify()
                            })),
                    );
                }
            }
            Step::Review | Step::Undo => {
                let undo = self.step == Step::Undo;
                if undo {
                    body=body.child(ui::section(format!("恢复上次继承前的 {} 项快捷键？",self.undo.as_ref().unwrap().count())))
                        .child(ui::note("若继承后改过相关文件，将停止撤销，保留你后来的修改。请先完全退出目标游戏。",cx));
                } else {
                    let r = self.review.as_ref().unwrap();
                    let from = self
                        .source
                        .read(cx)
                        .selected()
                        .map_or("", |v| v.label.as_str());
                    body = body
                        .child(ui::section(format!("从「{from}」继承 {n} 项快捷键")).truncate())
                        .child(ui::note(
                            "请先退出目标游戏。只保留最近一次继承的撤销记录，应用后可在这里恢复。",
                            cx,
                        ));
                    if !self.risks.is_empty() {
                        let ink = crate::transfers::waiting_ink(cx);
                        body = body.child(
                            ui::row()
                                .p_3()
                                .rounded(px(10.))
                                .bg(ink.opacity(0.08))
                                .child(ui::icon(Glyph::TriangleAlert).text_color(ink))
                                .child(div().flex_1().text_sm().text_color(ink).child(format!(
                                    "{} 项按键可能也会触发其他操作。请核对下方标记，或返回调整选择。",
                                    self.risks.len()
                                ))),
                        );
                    }
                    body = body.child(self.groups(r, cx));
                }
                footer = footer
                    .child(
                        Button::new("keys-back")
                            .outline()
                            .label("返回")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = 0;
                                s.step = if s.message.is_some() {
                                    Step::Done
                                } else {
                                    Step::Choose
                                };
                                s.top();
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("keys-apply")
                            .primary()
                            .label(if self.busy {
                                "正在保存…"
                            } else if undo {
                                "确认撤销"
                            } else if self.risks.is_empty() {
                                "确认继承"
                            } else {
                                "已核对，仍然继承"
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.commit(cx))),
                    );
            }
            Step::Done => {
                let label = self.message.clone().unwrap_or_default();
                body = body
                    .child(
                        ui::row()
                            .child(ui::icon(Glyph::Check).text_color(t.primary))
                            .child(
                                div()
                                    .id("keys-result")
                                    .role(Role::Status)
                                    .test_support()
                                    .aria_label(label.clone())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            ),
                    )
                    .child(ui::note("下次启动这份游戏时生效。来源游戏没有改变。", cx));
                footer = footer.child(close);
            }
        }
        ui::column()
            .gap_3()
            .child(
                div()
                    .id("keys-body")
                    .max_h((w.viewport_size().height - px(192.)).max(px(196.)))
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .pr_2()
                    .child(body),
            )
            .child(footer.pt_3().border_t_1().border_color(t.border))
    }
}
