use super::*;
use gpui_kit::base::TestSupportExt as _;
use ylmcl_contract::{
    ResourceFileCheck, ResourceHandleRequest, ResourceReceipt, ResourceSetEnabledRequest,
};
pub(super) fn check_label(v: ResourceFileCheck) -> &'static str {
    match v {
        ResourceFileCheck::Verified => "内容与收据一致",
        ResourceFileCheck::Modified => "文件内容已改变",
        ResourceFileCheck::Missing => "文件不存在",
        ResourceFileCheck::PlacementMismatch => "文件与登记位置不符",
    }
}
struct Overlay {
    model: Entity<Resources>,
    saved: bool,
    _sub: Subscription,
}
impl Resources {
    pub(super) fn overlay(&self, saved: bool, w: &mut Window, cx: &mut Context<Self>) {
        let model = cx.entity();
        let title = if saved {
            format!(
                "{}想试试的{}",
                self.scope
                    .as_ref()
                    .map_or_else(String::new, Row::display_name),
                caption(self.category)
            )
        } else if self.category == Cat::Modpack {
            "下载整合包".into()
        } else {
            "确认下载".into()
        };
        let view = cx.new(|cx| Overlay {
            _sub: cx.observe(&model, |_, _, cx| cx.notify()),
            model: model.clone(),
            saved,
        });
        w.open_dialog(cx, move |d, _, cx| {
            let active = !model.read(cx).installing;
            let m = model.clone();
            d.centered()
                .entrance(component::dialog::DialogEntrance::FadeSlide)
                .w(px(580.))
                .title(title.clone())
                .keyboard(active)
                .close_button(active)
                .overlay_closable(active)
                .child(view.clone())
                .on_close(move |_, _, cx| {
                    m.update(cx, |s, cx| {
                        s.saved_only = false;
                        s.chosen = None;
                        s.world_epoch += 1;
                        cx.notify()
                    })
                })
        })
    }
    pub(super) fn receipts(&self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let shelf = owner.read(cx).shelf.as_ref();
        let options = shelf
            .into_iter()
            .flat_map(|s| s.rows.iter())
            .filter(|r| r.instance.installed)
            .map(targets::choice)
            .collect::<Vec<_>>();
        let initial = targets::initial(
            &options,
            self.scope.as_ref().map(|r| r.instance.id.as_str()),
            shelf.and_then(|s| s.selected.as_deref()),
        );
        let svc = self.service.clone();
        let rt = self.rt.clone();
        let form = cx.new(|cx| {
            let p = picker::new(w, cx);
            let sub = cx.subscribe(&p, |s: &mut Receipts, _, Confirm(id): &Confirm, cx| {
                if !s.writing {
                    s.target = Some(id.clone());
                    s.warnings.clear();
                    s.reload(cx)
                }
            });
            let mut s = Receipts {
                picker: p,
                options,
                target: initial,
                rt,
                svc,
                rows: None,
                error: None,
                checks: Default::default(),
                confirm: None,
                warnings: Vec::new(),
                seq: 0,
                writing: false,
                _sub: sub,
            };
            s.reload(cx);
            s
        });
        w.open_dialog(cx, move |d, _, cx| {
            let free = !form.read(cx).writing;
            d.centered()
                .entrance(component::dialog::DialogEntrance::FadeSlide)
                .w(px(620.))
                .title("已安装资源")
                .keyboard(free)
                .overlay_closable(free)
                .close_button(free)
                .child(form.clone())
        })
    }
}
impl Render for Overlay {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = self.saved;
        self.model.update(cx, |s, cx| {
            let mut d = div()
                .id("resource-dialog-body")
                .max_h(w.viewport_size().height * 0.66)
                .overflow_y_scroll();
            if !saved {
                return d.child(s.confirmation(w, cx));
            }
            let close = Button::new("back-to-resource-list")
                .ghost()
                .label("返回目录")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.saved_only = false;
                    w.close_dialog(cx);
                    cx.notify()
                }));
            d = d.child(div().flex().justify_end().child(close));
            if let Some(e) = &s.bookmark_error {
                return d.child(e.clone()).child(
                    div().child(
                        Button::new("reload-saved")
                            .outline()
                            .label("重新读取")
                            .on_click(cx.listener(|s, _, _, cx| s.bookmark(None, cx))),
                    ),
                );
            }
            if s.bookmark_busy && s.bookmarks.is_empty() {
                return d.child("正在读取收藏…");
            }
            if s.bookmarks.is_empty() {
                d = d.child("还没有收藏的资源。在目录里把感兴趣的项目加入“想试试”。")
            } else {
                for p in &s.bookmarks {
                    d = d.child(s.result_row(&Arc::new(p.clone()), cx))
                }
            }
            d
        })
    }
}
struct Receipts {
    picker: Picker,
    options: Vec<Choice>,
    target: Option<String>,
    svc: Arc<AppService>,
    rt: Handle,
    seq: u64,
    rows: Option<Vec<ResourceReceipt>>,
    checks: std::collections::HashMap<String, String>,
    confirm: Option<String>,
    warnings: Vec<String>,
    writing: bool,
    error: Option<String>,
    _sub: Subscription,
}
impl Receipts {
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.confirm = None;
        self.checks.clear();
        self.rows = None;
        self.error = None;
        let Some(id) = self.target.clone() else {
            return;
        };
        let n = self.seq;
        let svc = self.svc.clone();
        let j = self.rt.spawn_blocking(move || {
            svc.list_installed_resources(&id)
                .map(|v| v.receipts)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = j.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if n == s.seq {
                    match r {
                        Ok(rows) => s.rows = Some(rows),
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    fn change(&mut self, r: &ResourceReceipt, remove: bool, cx: &mut Context<Self>) {
        if self.writing
            || Some(&r.instance_id) != self.target.as_ref()
            || remove && self.confirm.as_ref() != Some(&r.receipt_id)
        {
            return;
        }
        self.writing = true;
        self.error = None;
        self.warnings.clear();
        let svc = self.svc.clone();
        let row = r.clone();
        let j = self.rt.spawn_blocking(move || {
            if remove {
                svc.remove_resource(ResourceHandleRequest {
                    instance_id: row.instance_id,
                    receipt_id: row.receipt_id,
                })
                .map(|outcome| outcome.dependency_warnings)
            } else {
                svc.set_resource_enabled(ResourceSetEnabledRequest {
                    instance_id: row.instance_id,
                    receipt_id: row.receipt_id,
                    enabled: !row.enabled,
                })
                .map(|outcome| outcome.dependency_warnings)
            }
        });
        cx.spawn(async move |v, cx| {
            let r = j
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                match r {
                    Ok(warnings) => {
                        s.warnings = warnings;
                        s.reload(cx);
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn check(&mut self, r: &ResourceReceipt, cx: &mut Context<Self>) {
        let id = r.receipt_id.clone();
        let n = self.seq;
        let svc = self.svc.clone();
        let req = ResourceHandleRequest {
            instance_id: r.instance_id.clone(),
            receipt_id: id.clone(),
        };
        self.checks.insert(id.clone(), "正在核对…".into());
        let j = self.rt.spawn_blocking(move || svc.check_resource_file(req));
        cx.spawn(async move |v, cx| {
            let r = j
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.seq == n {
                    s.checks.insert(
                        id,
                        r.map_or_else(
                            |e| e,
                            |state| {
                                match state {
                                    ResourceFileCheck::Verified => "内容与收据一致",
                                    ResourceFileCheck::Modified => "文件内容已改变",
                                    ResourceFileCheck::Missing => "文件不存在",
                                    ResourceFileCheck::PlacementMismatch => "文件与登记位置不符",
                                }
                                .into()
                            },
                        ),
                    );
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Receipts {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        picker::sync(
            &self.picker,
            self.options.clone(),
            self.target.as_ref(),
            w,
            cx,
        );
        let selected = self
            .options
            .iter()
            .find(|item| self.target.as_ref() == Some(&item.value));
        let mut d = div()
            .flex()
            .flex_col()
            .gap_2()
            .child("查看哪份游戏的资源")
            .child(
                div().h(px(36.)).child(
                    Field::new(&self.picker)
                        .accessibility_label("管理资源的实例")
                        .disabled(self.options.is_empty() || self.writing)
                        .placeholder("选择已安装的游戏"),
                ),
            );
        if let Some(item) = selected {
            d = d.child(
                div()
                    .id("selected-receipts-game")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(format!("{} · {}", item.label, item.detail))
                    .child(ui::note(item.detail.clone(), cx)),
            );
        }
        if self.options.is_empty() {
            d = d.child(
                div()
                    .id("no-installed-target")
                    .role(Role::Status)
                    .aria_label("还没有已安装的游戏实例。")
                    .child("还没有已安装的游戏实例。"),
            )
        } else if self.target.is_none() {
            d = d.child(format!(
                "请选择要查看的游戏，共 {} 份可选。",
                self.options.len()
            ))
        } else if self.rows.is_none() && self.error.is_none() {
            d = d.child("正在读取已安装资源…")
        }
        if let Some(rows) = &self.rows {
            if rows.is_empty() {
                d = d.child("这个实例还没有通过启动器安装的社区资源。")
            }
            for r in rows {
                let a = r.clone();
                let b = r.clone();
                let c = r.clone();
                let key = r.receipt_id.clone();
                let mut actions = div().flex().items_center().flex_wrap().gap_1();
                if self.confirm.as_ref() == Some(&key) {
                    if let Some(target) = selected {
                        actions =
                            actions.child(ui::note(format!("将从「{}」移除", target.label), cx))
                    }
                    actions = actions
                        .child(
                            Button::new(SharedString::from(format!("keep-{key}")))
                                .outline()
                                .label("取消")
                                .disabled(self.writing)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.confirm = None;
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("remove-{key}")))
                                .danger()
                                .label("确认移除资源")
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| s.change(&a, true, cx))),
                        )
                } else {
                    let toggle = if r.enabled { "停用" } else { "启用" };
                    let k = key.clone();
                    actions = actions
                        .child(
                            Button::new(SharedString::from(format!("check-{key}")))
                                .ghost()
                                .label("核对文件")
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| s.check(&a, cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("toggle-{key}")))
                                .outline()
                                .label(toggle)
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| s.change(&b, false, cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("ask-{key}")))
                                .ghost()
                                .label("移除")
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.confirm = Some(k.clone());
                                    cx.notify()
                                })),
                        )
                }
                d = d.child(
                    div()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(c.file_name))
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{} · {}{}",
                                    if c.enabled {
                                        "登记位置"
                                    } else {
                                        "停用位置"
                                    },
                                    c.relative_path,
                                    if c.enabled { "" } else { ".disabled" }
                                )),
                        )
                        .child(actions)
                        .children(self.checks.get(&key).cloned()),
                );
            }
        }
        if !self.warnings.is_empty() {
            d = d.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "操作已完成 · 依赖待核验
{}",
                        self.warnings.join(
                            "
"
                        )
                    )),
            );
        }
        if let Some(e) = &self.error {
            d = d
                .child(div().text_color(cx.theme().danger).child(e.clone()))
                .child(
                    div().child(
                        Button::new("reload-receipts")
                            .outline()
                            .label("重新读取")
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, _, _, cx| s.reload(cx))),
                    ),
                )
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("receipt-scroller")
                    .max_h(w.viewport_size().height * 0.65)
                    .overflow_y_scroll()
                    .child(d),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .child(
                        Button::new("close-receipts")
                            .outline()
                            .label("关闭")
                            .disabled(self.writing)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
            )
    }
}
