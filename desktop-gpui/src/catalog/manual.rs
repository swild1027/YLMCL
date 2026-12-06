use super::*;
use gpui_kit::component::{Icon, WindowExt};
struct Form {
    owner: WeakEntity<Catalog>,
    name: Entity<InputState>,
    game: Entity<InputState>,
    player: Entity<InputState>,
    java: Entity<InputState>,
    release: Entity<InputState>,
    loader: Picker,
    kind: String,
    versions: Picker,
    suggested: Vec<Choice>,
    extra: crate::disclosure::Disclosure,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}
impl Catalog {
    pub(super) fn manual(&self, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let initial = self
            .games
            .iter()
            .filter(|g| g.channel.as_str() == "release")
            .map(|g| Choice::new(&g.id, &g.id, g.released.get(..10).unwrap_or("")))
            .collect::<Vec<_>>();
        let form = cx.new(|cx| {
            let field = |hint: &'static str, cx: &mut Context<Form>, w: &mut Window| {
                cx.new(|cx| InputState::new(w, cx).placeholder(hint))
            };
            let name = field("例如：我的生存世界", cx, w);
            let game = field("例如 1.20.1", cx, w);
            let player = field("Player", cx, w);
            let java = field("自动选择游戏 Java", cx, w);
            let release = field("输入组件精确版本", cx, w);
            if let Some(v) = initial.first() {
                game.update(cx, |i, cx| i.set_value(v.value.clone(), w, cx))
            }
            let loader = picker::new(w, cx);
            let versions = picker::new(w, cx);
            let val = initial.first().map(|c| c.value.clone());
            picker::sync(&versions, initial.clone(), val.as_ref(), w, cx);
            let win = w.window_handle();
            let mut subs = vec![
                cx.subscribe(&loader, |s: &mut Form, _, Confirm(v): &Confirm, cx| {
                    s.kind = v.clone();
                    cx.notify()
                }),
                cx.subscribe(&versions, move |s, _, Confirm(v): &Confirm, cx| {
                    let v = v.clone();
                    let e = s.game.clone();
                    cx.defer(move |cx| {
                        let _ =
                            win.update(cx, |_, w, cx| e.update(cx, |i, cx| i.set_value(v, w, cx)));
                    });
                }),
            ];
            for f in [&name, &game, &release] {
                subs.push(cx.subscribe(f, |_, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify()
                    }
                }))
            }
            Form {
                owner,
                name,
                game,
                player,
                java,
                release,
                loader,
                versions,
                suggested: initial,
                kind: String::new(),
                busy: false,
                extra: Default::default(),
                error: None,
                _subs: subs,
            }
        });
        let size = (w.viewport_size().width - px(36.)).min(px(540.));
        w.open_dialog(cx, move |d, _, cx| {
            d.centered()
                .entrance(component::dialog::DialogEntrance::FadeSlide)
                .w(size)
                .title("创建游戏实例")
                .keyboard(!form.read(cx).busy)
                .overlay_closable(!form.read(cx).busy)
                .close_button(!form.read(cx).busy)
                .child(form.clone())
        });
    }
}
impl Form {
    fn create(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let read = |f: &Entity<InputState>| f.read(cx).value().trim().to_owned();
        let mut req = CreateInstanceRequest::new(read(&self.name), read(&self.game));
        if !self.kind.is_empty() {
            req.components.push(InstanceComponent {
                id: self.kind.clone(),
                version: read(&self.release),
                source: None,
            })
        }
        let val = read(&self.player);
        req.player_name = (!val.is_empty()).then_some(val);
        let path = read(&self.java);
        req.java = (!path.is_empty()).then(|| path.into());
        let Some(c) = self.owner.upgrade() else {
            return;
        };
        let svc = c.read(cx).service.clone();
        let task = c.read(cx).runtime.spawn_blocking(move || {
            svc.create_instance(req)
                .map(|i| i.id)
                .map_err(|e| e.message)
        });
        self.busy = true;
        self.error = None;
        let win = w.window_handle();
        let owner = self.owner.clone();
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            match r {
                Ok(id) => {
                    let _ = win.update(cx, |_, w, cx| w.close_dialog(cx));
                    let _ = owner.update(cx, |_, cx| cx.emit(CatalogEvent::ManualCreated(id)));
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify()
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
}
impl Render for Form {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |l: &'static str, i: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(l)
                .child(Input::new(i).aria_label(l).disabled(self.busy))
        };
        let kinds = std::iter::once(Choice::new("", "原版", ""))
            .chain(LANES.iter().map(|(id, l)| Choice::new(*id, *l, "")))
            .collect();
        picker::sync(&self.loader, kinds, Some(&self.kind), w, cx);
        let value = self.game.read(cx).value().to_string();
        picker::sync(&self.versions, self.suggested.clone(), Some(&value), w, cx);
        let disabled = self.busy
            || self.name.read(cx).value().trim().is_empty()
            || self.game.read(cx).value().trim().is_empty()
            || !self.kind.is_empty() && self.release.read(cx).value().trim().is_empty();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("manual-fields")
                    .max_h(w.viewport_size().height * 0.62)
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(field("实例名称", &self.name))
                            .child(field("Minecraft 精确版本", &self.game))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("或从官方正式版目录选择"),
                            )
                            .child(
                                div().h(px(35.)).child(
                                    Select::new(&self.versions)
                                        .accessibility_label("官方正式版")
                                        .placeholder("从版本目录选取")
                                        .disabled(self.busy),
                                ),
                            )
                            .child("组件")
                            .child(
                                div().h(px(35.)).child(
                                    Select::new(&self.loader)
                                        .accessibility_label("实例组件")
                                        .disabled(self.busy),
                                ),
                            )
                            .when(!self.kind.is_empty(), |d| {
                                d.child(field("组件精确版本", &self.release))
                            })
                            .child(
                                self.extra
                                    .button("manual-advanced", "运行身份与 Java", w, cx)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.extra.toggle(cx.reduce_motion());
                                        cx.notify()
                                    })),
                            )
                            .when(self.extra.open(), |d| {
                                d.child(field("离线玩家名称", &self.player))
                                    .child(field("游戏 Java（可选）", &self.java))
                                    .child(
                                        div().child(
                                            Button::new("manual-java")
                                                .outline()
                                                .icon(Icon::from(assets::IconName::FolderOpen))
                                                .label("浏览")
                                                .disabled(self.busy)
                                                .on_click(cx.listener(|s, _, w, cx| {
                                                    plan::choose_path(s.java.clone(), w, cx)
                                                })),
                                        ),
                                    )
                            }),
                    ),
            )
            .children(
                self.error
                    .as_ref()
                    .map(|e| div().text_color(cx.theme().danger).child(e.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-manual")
                            .outline()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("confirm-manual")
                            .primary()
                            .label("创建实例")
                            .disabled(disabled)
                            .on_click(cx.listener(|s, _, w, cx| s.create(w, cx))),
                    ),
            )
    }
}
