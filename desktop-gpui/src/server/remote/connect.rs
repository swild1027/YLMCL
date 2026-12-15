use super::*;
use gpui_kit::component::input::InputContentType;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Instance {
    instance: String,
    daemon: Option<String>,
    name: String,
}
#[derive(Deserialize)]
struct Discovery {
    instances: Vec<Instance>,
    next: Option<u64>,
}
#[derive(Deserialize)]
struct Connected {
    id: String,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Provider {
    Mcsm,
    Pterodactyl,
}
impl Provider {
    fn id(self) -> &'static str {
        if self == Self::Mcsm {
            "mcsm"
        } else {
            "pterodactyl"
        }
    }
    fn label(self) -> &'static str {
        if self == Self::Mcsm {
            "MCSManager"
        } else {
            "翼龙 · Client API 1.x"
        }
    }
}

pub(in crate::server) struct Connect {
    pipe: Gateway,
    owner: WeakEntity<Workspace>,
    window: AnyWindowHandle,
    renew: Option<ServerRow>,
    provider: Provider,
    provider_picker: Picker,
    instance_picker: Picker,
    base: Entity<InputState>,
    key: Entity<InputState>,
    daemon: Entity<InputState>,
    instance: Entity<InputState>,
    power: bool,
    backup_write: bool,
    manual: bool,
    instances: BTreeMap<String, Instance>,
    order: Vec<String>,
    chosen: Option<String>,
    next: Option<u64>,
    generation: u64,
    reading: bool,
    writing: bool,
    issue: Option<String>,
    discovered_empty: bool,
    _subscriptions: Vec<Subscription>,
}

impl Connect {
    pub(in crate::server) fn new(
        pipe: Gateway,
        owner: WeakEntity<Workspace>,
        renew: Option<ServerRow>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let provider = if renew.as_ref().and_then(|r| r.provider.as_deref()) == Some("pterodactyl")
        {
            Provider::Pterodactyl
        } else {
            Provider::Mcsm
        };
        let provider_picker = picker::new(w, cx);
        let instance_picker = picker::new(w, cx);
        picker::sync(
            &provider_picker,
            [Provider::Mcsm, Provider::Pterodactyl]
                .into_iter()
                .map(|p| Choice::new(p.id(), p.label(), ""))
                .collect(),
            Some(&provider.id().to_owned()),
            w,
            cx,
        );
        let base = cx.new(|cx| InputState::new(w, cx).placeholder("https://panel.example.com"));
        let key = cx.new(|cx| {
            let mut s = InputState::new(w, cx);
            s.set_masked(true, w, cx);
            s
        });
        let daemon = cx.new(|cx| InputState::new(w, cx));
        let instance = cx.new(|cx| InputState::new(w, cx));
        let prov = cx.subscribe(&provider_picker, |s: &mut Self, _, e: &Confirm, cx| {
            s.provider = if e.0 == "pterodactyl" {
                Provider::Pterodactyl
            } else {
                Provider::Mcsm
            };
            s.reset(cx);
            s.manual = false;
            s.power = false;
            s.backup_write = false;
            let w = s.window;
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |s, cx| {
                        for field in [&s.key, &s.daemon, &s.instance] {
                            field.update(cx, |input, cx| input.set_value("", w, cx));
                        }
                    });
                });
            });
            cx.notify();
        });
        let pick = cx.subscribe(&instance_picker, |s: &mut Self, _, e: &Confirm, cx| {
            if s.chosen.as_deref().is_some_and(|id| id != e.0) {
                s.clear_grants();
            }
            s.chosen = Some(e.0.clone());
            cx.notify();
        });
        let mut subscriptions = vec![prov, pick];
        for field in [&base, &key] {
            subscriptions.push(cx.subscribe(field, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.reset(cx);
                    if s.manual {
                        let window = s.window;
                        let owner = cx.weak_entity();
                        let generation = s.generation;
                        cx.defer(move |cx| {
                            let _ = window.update(cx, |_, w, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    if s.generation == generation {
                                        for field in [&s.daemon, &s.instance] {
                                            field.update(cx, |i, cx| i.set_value("", w, cx));
                                        }
                                    }
                                });
                            });
                        });
                    }
                    cx.notify();
                }
            }));
        }
        for field in [&daemon, &instance] {
            subscriptions.push(cx.subscribe(field, |s: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) && s.manual {
                    s.issue = None;
                    s.clear_grants();
                    cx.notify();
                }
            }));
        }
        Self {
            window: w.window_handle(),
            pipe,
            owner,
            provider,
            power: renew.as_ref().is_some_and(|r| r.panel.power),
            backup_write: renew.as_ref().is_some_and(|r| r.panel.backup_write),
            renew,
            provider_picker,
            instance_picker,
            base,
            key,
            daemon,
            instance,
            manual: false,
            instances: BTreeMap::new(),
            order: Vec::new(),
            chosen: None,
            next: None,
            generation: 0,
            reading: false,
            writing: false,
            issue: None,
            discovered_empty: false,
            _subscriptions: subscriptions,
        }
    }
    // A grant belongs to the target the person was looking at, not
    // another panel selected before the form is submitted.
    fn clear_grants(&mut self) {
        if self.renew.is_none() {
            self.power = false;
            self.backup_write = false;
        }
    }
    fn reset(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_some() || self.manual {
            self.clear_grants()
        }
        self.discovered_empty = false;
        self.generation += 1;
        self.instances.clear();
        self.order.clear();
        self.chosen = None;
        self.next = None;
        self.reading = false;
        self.issue = None;
        self.instance_picker.update(cx, |p, cx| p.close(cx));
    }
    fn credentials(&self, cx: &App) -> Result<Value, String> {
        let base = self
            .renew
            .as_ref()
            .map(|row| row.root.clone())
            .unwrap_or_else(|| self.base.read(cx).value().trim().to_owned());
        let secret = self.key.read(cx).value();
        if base.is_empty() {
            return Err("请输入管理面板的网址。".into());
        }
        if secret.trim().is_empty() {
            return Err("请输入面板 API 密钥。".into());
        }
        Ok(json!({"provider":self.provider.id(),"base":base,"key":secret.as_ref()}))
    }
    fn discover(&mut self, page: u64, cx: &mut Context<Self>) {
        if self.reading || self.writing {
            return;
        }
        let mut args = match self.credentials(cx) {
            Ok(v) => v,
            Err(e) => {
                self.issue = Some(e);
                cx.notify();
                return;
            }
        };
        if page == 1 {
            self.reset(cx);
        }
        self.reading = true;
        self.issue = None;
        args["page"] = json!(page);
        let generation = self.generation;
        let window = self.window;
        let task = self.pipe.call::<Discovery>("panelDiscover", args);
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.generation != generation {
                        return;
                    }
                    s.reading = false;
                    match result {
                        Ok(rows) => {
                            for candidate in rows.instances {
                                let id = format!(
                                    "{}/{}",
                                    candidate.daemon.as_deref().unwrap_or(""),
                                    candidate.instance
                                );
                                if !s.instances.contains_key(&id) {
                                    s.order.push(id.clone());
                                    s.instances.insert(id, candidate);
                                }
                            }
                            s.next = rows.next;
                            s.discovered_empty = s.next.is_none() && s.instances.is_empty();
                            let options = s
                                .order
                                .iter()
                                .filter_map(|key| {
                                    let row = s.instances.get(key)?;
                                    Some(Choice::new(
                                        key,
                                        &row.name,
                                        format!("实例 {}", row.instance),
                                    ))
                                })
                                .collect();
                            picker::sync(&s.instance_picker, options, s.chosen.as_ref(), w, cx);
                        }
                        Err(e) => s.issue = Some(e),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.reading {
            return;
        }
        let mut args = match self.credentials(cx) {
            Ok(v) => v,
            Err(e) => {
                self.issue = Some(e);
                cx.notify();
                return;
            }
        };
        let choice = if let Some(r) = &self.renew {
            r.panel
                .instance
                .clone()
                .map(|id| (id, r.panel.daemon.clone().unwrap_or_default()))
        } else if self.manual {
            Some((
                self.instance.read(cx).value().trim().to_owned(),
                self.daemon.read(cx).value().trim().to_owned(),
            ))
        } else {
            self.chosen
                .as_ref()
                .and_then(|k| self.instances.get(k))
                .map(|r| (r.instance.clone(), r.daemon.clone().unwrap_or_default()))
        };
        let Some((instance, daemon)) = choice.filter(|(id, node)| {
            !id.is_empty() && (self.provider == Provider::Pterodactyl || !node.is_empty())
        }) else {
            self.issue = Some("请先指定一台游戏服。".into());
            cx.notify();
            return;
        };
        args["daemon"] = json!(daemon);
        args["instance"] = json!(instance);
        args["power"] = json!(self.power);
        args["backupWrite"] = json!(self.backup_write);
        self.writing = true;
        self.issue = None;
        let owner = self.owner.clone();
        let form = cx.entity_id();
        let task = self.pipe.call::<Connected>("panelConnect", args);
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            match result {
                Ok(row) => {
                    let _ = owner.update(cx, |workspace, cx| {
                        workspace.panel_connected(form, row.id, cx)
                    });
                }
                Err(e) => {
                    let _ = view.update(cx, |s, cx| {
                        s.writing = false;
                        s.issue = Some(e);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn entry(
        label: &'static str,
        model: &Entity<InputState>,
        disabled: bool,
        secret: bool,
        cx: &App,
    ) -> Div {
        let input = Input::new(model).aria_label(label).disabled(disabled);
        let input = if secret {
            input.content_type(InputContentType::Password)
        } else {
            input
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(small(label, cx))
            .child(input)
    }
}

impl Render for Connect {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui;
        let renew = self.renew.is_some();
        let credentials = (renew || !self.base.read(cx).value().trim().is_empty())
            && !self.key.read(cx).value().trim().is_empty();
        let chosen = self.chosen.as_ref().and_then(|id| self.instances.get(id));
        let manual_ready = self.manual
            && !self.daemon.read(cx).value().trim().is_empty()
            && !self.instance.read(cx).value().trim().is_empty();
        let selected = renew || manual_ready || (!self.manual && chosen.is_some());
        let target = if self.manual {
            if manual_ready {
                "已指定节点与实例".into()
            } else {
                "请填写节点与实例 ID".into()
            }
        } else if let Some(row) = self.renew.as_ref() {
            row.name.clone()
        } else {
            chosen
                .map(|v| v.name.clone())
                .unwrap_or_else(|| "尚未选择实例".into())
        };
        let controls=ui::panel(cx).flex_1().min_w(px(360.)).gap_2()
            .child(ui::row().child(ui::section(if renew{"更新连接"}else{"连接信息"}))
               .child(ui::explain("panel-key-help","面板密钥","使用管理面板的网址和对应账号的密钥。只向你信任的面板提交密钥。","读取实例不会接管服务端。确认接入时还需要选择目标，后续操作同时受面板账号和右侧授权限制。",cx)));
        let controls = if let Some(row) = &self.renew {
            controls
                .child(heading(row.name.clone()))
                .child(small(format!("{} · {}", row.kind, row.root), cx))
                .child(Self::entry(
                    "新的面板 API 密钥",
                    &self.key,
                    self.writing,
                    true,
                    cx,
                ))
        } else {
            controls
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(small("游戏管理面板", cx))
                        .child(
                            div().w_full().h(px(38.)).child(
                                Field::new(&self.provider_picker)
                                    .accessibility_label("游戏管理面板")
                                    .disabled(self.writing),
                            ),
                        ),
                )
                .child(Self::entry("面板地址", &self.base, self.writing, false, cx))
                .child(Self::entry(
                    "面板 API 密钥",
                    &self.key,
                    self.writing,
                    true,
                    cx,
                ))
                .child(small(
                    if self.provider == Provider::Mcsm {
                        "使用管理面板的网址，填写 MCSManager 账号的 API 密钥。"
                    } else {
                        "请使用翼龙账号的 Client API 密钥。此处不需要 Application 管理密钥。"
                    },
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("panel-discover")
                                .outline()
                                .label(if self.reading {
                                    "正在读取…"
                                } else {
                                    "读取可管理实例"
                                })
                                .disabled(!credentials || self.reading || self.writing)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if s.manual {
                                        s.clear_grants();
                                    }
                                    s.manual = false;
                                    s.discover(1, cx);
                                })),
                        )
                        .when(self.provider == Provider::Mcsm, |d| {
                            d.child(
                                Button::new("panel-manual")
                                    .ghost()
                                    .label(if self.manual {
                                        "改为选择实例"
                                    } else {
                                        "按节点与实例 ID 连接"
                                    })
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.manual = !s.manual;
                                        s.clear_grants();
                                        s.issue = None;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when(!self.manual && !self.order.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(small("绑定哪一台游戏服", cx))
                            .child(
                                div().h(rems(2.4)).child(
                                    Field::new(&self.instance_picker)
                                        .accessibility_label("绑定哪一台游戏服")
                                        .placeholder("请选择实例")
                                        .search_placeholder("搜索实例")
                                        .disabled(self.writing),
                                ),
                            ),
                    )
                })
                .when_some(self.next.filter(|_| !self.manual), |d, page| {
                    d.child(
                        div().flex().child(
                            Button::new("panel-next")
                                .outline()
                                .label("读取下一页实例")
                                .disabled(self.reading || self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| s.discover(page, cx))),
                        ),
                    )
                })
                .when(self.manual, |d| {
                    d.child(
                        ui::row()
                            .items_start()
                            .gap_3()
                            .child(ui::column().flex_1().child(Self::entry(
                                "节点 ID（daemonId）",
                                &self.daemon,
                                self.writing,
                                false,
                                cx,
                            )))
                            .child(ui::column().flex_1().child(Self::entry(
                                "游戏实例 ID（uuid）",
                                &self.instance,
                                self.writing,
                                false,
                                cx,
                            ))),
                    )
                })
                .when(!self.manual && self.discovered_empty, |d| {
                    d.child(ui::note(
                        "没有读到可管理的实例。请核对账号授权或选择其他面板。",
                        cx,
                    ))
                })
        };
        let grants = ui::panel(cx)
            .w(relative(0.421))
            .min_w(px(290.))
            .gap_3()
            .child(ui::section("接入范围"))
            .child(ui::note(target, cx))
            .child(
                ui::column()
                    .gap_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Checkbox::new("panel-allow-power")
                            .label("允许启停这台实例")
                            .checked(self.power)
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, checked, _, cx| {
                                s.power = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("panel-allow-backup")
                            .label("允许创建面板备份或 ZIP 归档")
                            .checked(self.backup_write)
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, checked, _, cx| {
                                s.backup_write = *checked;
                                cx.notify();
                            })),
                    )
                    .child(small(
                        if renew {
                            "权限仍受面板账号限制，验证不会启停服务器。"
                        } else {
                            "切换目标请重新核对授权。接入不会启停服务器，操作仍受面板账号权限限制。"
                        },
                        cx,
                    )),
            )
            .children(
                self.issue
                    .as_ref()
                    .map(|e| inline_notice(&Err(e.clone()), cx)),
            )
            .when(!credentials, |d| {
                d.child(ui::note(
                    if renew {
                        "请输入新的面板密钥。"
                    } else {
                        "先填写面板网址与密钥。"
                    },
                    cx,
                ))
            })
            .when(credentials && !selected && !self.manual, |d| {
                d.child(ui::note("请先读取实例，选择要接入的服务器。", cx))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("panel-submit")
                            .primary()
                            .label(if self.writing {
                                "正在验证…"
                            } else if renew {
                                "验证并保存"
                            } else {
                                "验证并接入"
                            })
                            .h(px(39.))
                            .disabled(self.writing || self.reading || !credentials || !selected)
                            .on_click(cx.listener(|s, _, _, cx| s.submit(cx))),
                    )
                    .child(
                        Button::new("panel-dismiss")
                            .outline()
                            .label("取消")
                            .h(px(39.))
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, _, _, cx| {
                                let owner = s.owner.clone();
                                let renew = s.renew.is_some();
                                cx.defer(move |cx| {
                                    let _ = owner.update(cx, |w, cx| w.dismiss_panel(renew, cx));
                                });
                            })),
                    ),
            );
        ui::row()
            .w_full()
            .gap_4()
            .items_start()
            .flex_wrap()
            .child(controls)
            .child(grants)
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Connect, Gateway};
    use gpui_kit::{
        AppContext as _, TestAppContext, WeakEntity, component::Root, px, size, test::TestWindowExt,
    };

    #[gpui_kit::test]
    fn panel_grants_are_independent_in_the_real_connect_form(cx: &mut TestAppContext) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let fixture = tempfile::tempdir().unwrap();
        let gateway = Gateway::new(fixture.path().to_path_buf(), runtime.handle().clone());
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(760.), px(740.)), |w, cx| {
            let form = cx.new(|cx| Connect::new(gateway, WeakEntity::new_invalid(), None, w, cx));
            Root::new(form, w, cx)
        });
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let power = w.find("panel-allow-power");
            let backup = w.find("panel-allow-backup");
            assert_eq!(power.checked(), Some(false));
            assert_eq!(backup.checked(), Some(false));
            assert!(power.bounds().bottom() <= backup.bounds().top());
            w.click("panel-allow-backup", cx);
            assert_eq!(w.find("panel-allow-power").checked(), Some(false));
            assert_eq!(w.find("panel-allow-backup").checked(), Some(true));
            w.click("panel-allow-power", cx);
            assert_eq!(w.find("panel-allow-power").checked(), Some(true));
            assert_eq!(w.find("panel-allow-backup").checked(), Some(true));
            w.click("panel-manual", cx);
            assert_eq!(w.find("panel-allow-power").checked(), Some(false));
            assert_eq!(w.find("panel-allow-backup").checked(), Some(false));
            assert_eq!(w.find("panel-submit").disabled(), Some(true));
        })
        .unwrap();
    }
}
