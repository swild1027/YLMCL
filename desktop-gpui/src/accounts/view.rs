use super::*;
use crate::ui;
use gpui_kit::{assets::IconName as Glyph, component::Icon};
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn actions() -> Div {
    row().flex_wrap()
}
fn muted(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn icon(g: Glyph) -> Icon {
    Icon::from(g).size(px(16.))
}
impl Panel {
    fn saved_row(&self, a: &AccountSummary, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let busy = self.writing || self.loading;
        let selected = self
            .accounts
            .as_ref()
            .and_then(|r| r.selected_account_id.as_ref())
            == Some(&a.account_id);
        let id = a.account_id.clone();
        let remove = id.clone();
        let name = a.player_name.clone();
        let reauth = a.needs_reauth;
        let face = div()
            .size(px(35.))
            .rounded(px(5.))
            .overflow_hidden()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.background);
        let face = match self.faces.get(&id) {
            Some(Face::Ready(im)) => face.child(img(im.clone()).size_full()),
            _ => face.child(icon(Glyph::Users).text_color(t.muted_foreground)),
        };
        let mut normal = row()
            .w_full()
            .px_1()
            .py(px(3.))
            .min_w_0()
            .rounded(px(9.))
            .when(selected, |d| d.bg(t.accent))
            .when(!busy, |d| {
                d.hover(|d| {
                    d.bg(ui::row_hover(
                        if selected { t.accent } else { t.secondary },
                        cx,
                    ))
                })
            })
            .child(ui::row_body(
                Button::new(SharedString::from(format!("account-{id}")))
                    .min_w_0()
                    .flex_1()
                    .justify_start()
                    .h(px(54.))
                    .accessibility_label(format!(
                        "{} {} · {}{}",
                        if reauth {
                            "重新登录"
                        } else {
                            "选择账号"
                        },
                        a.player_name,
                        kind(&id),
                        if selected { " · 当前默认" } else { "" }
                    ))
                    .disabled(busy)
                    .child(
                        row()
                            .size_full()
                            .min_w_0()
                            .child(face)
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .items_start()
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(a.player_name.clone()),
                                    )
                                    .child(muted(
                                        format!(
                                            "{}{}{}",
                                            kind(&id),
                                            if selected { " · 当前默认" } else { "" },
                                            if reauth { " · 需重新登录" } else { "" }
                                        ),
                                        cx,
                                    )),
                            )
                            .when(selected, |d| {
                                d.child(icon(Glyph::Check).text_color(t.primary))
                            }),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if reauth {
                            if id.starts_with("littleskin-") {
                                s.add_local_form(false, w, cx);
                                s.user.update(cx, |i, cx| i.set_value(name.clone(), w, cx))
                            } else {
                                s.start_ms(cx)
                            }
                        } else if !selected {
                            s.edit(Edit::Choose(Some(id.clone())), cx)
                        }
                    })),
            ));
        normal = normal.child(
            Button::new(SharedString::from(format!("remove-{remove}")))
                .ghost()
                .icon(icon(Glyph::Trash))
                .tooltip("从本机移除这个账号")
                .accessibility_label(format!("移除账号 {} · {}", a.player_name, kind(&remove)))
                .disabled(busy)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.removing = Some(remove.clone());
                    s.error = None;
                    cx.notify()
                })),
        );
        let mut tile = div()
            .min_w_0()
            .border_t_1()
            .border_color(t.border)
            .child(normal);
        if self.removing.as_ref() == Some(&a.account_id) {
            let remove = a.account_id.clone();
            tile = tile.child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(format!(
                        "从本机移除 {}？{}{}",
                        a.player_name,
                        if a.account_id.starts_with("offline-") {
                            " 不会删除皮肤或存档。"
                        } else {
                            " 下次使用需要重新登录。"
                        },
                        if selected {
                            " 移除后会改用实例身份。"
                        } else {
                            ""
                        }
                    ))
                    .child(
                        actions()
                            .justify_end()
                            .child(
                                Button::new("keep-account")
                                    .outline()
                                    .label("保留")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.removing = None;
                                        cx.notify()
                                    })),
                            )
                            .child(
                                Button::new("confirm-remove-account")
                                    .danger()
                                    .label("确认移除")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.edit(Edit::Remove(remove.clone()), cx)
                                    })),
                            ),
                    ),
            );
        }
        tile
    }
    fn add_local_form(&mut self, offline: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.add_offline = offline;
        self.little = !offline;
        self.removing = None;
        self.error = None;
        self.notice = None;
        self.fresh_password(w, cx);
        let field = if offline {
            self.name.clone()
        } else {
            self.user.clone()
        };
        field.update(cx, |i, cx| i.set_value("", w, cx));
        w.defer(cx, move |w, cx| {
            field.read(cx).focus_handle(cx).focus(w, cx)
        });
        cx.notify()
    }
    fn accounts_view(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let busy = self.writing || self.loading;
        let mut d = div().min_w_0().flex().flex_col().gap_3().child(
            row()
                .justify_between()
                .child(
                    div()
                        .child(ui::row().child(title("默认启动身份"))
                            .child(ui::explain("account-guide","启动身份",
                                "首页显示本次实际使用的角色。为某份游戏单独指定身份后，会优先使用它。",
                                "离线名称和在线账号可能对应不同的玩家编号。切换后，即使打开同一个世界，背包和进度也可能不同。",cx))),
                )
                .child(
                    Button::new("refresh-accounts")
                        .ghost()
                        .icon(icon(Glyph::RefreshCw))
                        .accessibility_label("刷新账号列表").tooltip("刷新账号和头像")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                ),
        );
        let Some(list) = &self.accounts else {
            return d.child(muted(
                if self.loading {
                    "正在读取本机账号…"
                } else {
                    "账号列表暂不可用，可以用上面的刷新按钮重试。"
                },
                cx,
            ));
        };
        let selected = list
            .selected_account_id
            .as_ref()
            .and_then(|id| list.accounts.iter().find(|a| &a.account_id == id));
        let name = selected
            .map_or(self.instance.as_str(), |a| a.player_name.as_str())
            .to_owned();
        let face = selected
            .and_then(|a| self.faces.get(&a.account_id))
            .and_then(|f| match f {
                Face::Ready(im) => Some(im.clone()),
                _ => None,
            });
        d = d.child(
            row()
                .gap_4()
                .w_full()
                .border_1()
                .border_color(t.primary.opacity(0.23))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(t.accent, 0.),
                    linear_color_stop(crate::theme::paper(cx), 1.),
                ))
                .rounded(px(12.))
                .px(px(14.))
                .py(px(16.))
                .child(
                    div()
                        .size(px(48.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(t.background.opacity(0.72))
                        .overflow_hidden()
                        .when(face.is_none(), |b| {
                            b.child(
                                Icon::from(Glyph::UserRound)
                                    .size(px(26.))
                                    .text_color(t.primary),
                            )
                        })
                        .children(face.map(|im| img(im).size_full())),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(19.))
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(name),
                        )
                        .child(muted(
                            selected.map_or("跟随游戏的离线身份", |a| kind(&a.account_id)),
                            cx,
                        )),
                )
                .when(selected.is_some(), |d| {
                    d.child(
                        Button::new("instance-identity")
                            .outline()
                            .label("使用实例身份")
                            .tooltip("取消全局默认账号，各游戏仍保留自己的启动设置")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.edit(Edit::Choose(None), cx))),
                    )
                }),
        );
        for offline in [true, false] {
            let group: Vec<_> = list
                .accounts
                .iter()
                .filter(|a| a.account_id.starts_with("offline-") == offline)
                .collect();
            let mut family = div().flex().flex_col().gap_2().pt_2();
            let mut buttons = actions();
            if offline {
                buttons = buttons.child(
                    Button::new("add-offline")
                        .outline()
                        .icon(icon(Glyph::Plus))
                        .label("添加离线账号")
                        .tooltip("在本机按玩家名区分角色，不需要在线登录")
                        .disabled(busy || self.add_offline)
                        .on_click(cx.listener(|s, _, w, cx| s.add_local_form(true, w, cx))),
                )
            } else {
                buttons = buttons
                    .child(
                        Button::new("add-little")
                            .outline()
                            .icon(icon(Glyph::Plus))
                            .label("添加 LittleSkin 账号")
                            .tooltip("使用 LittleSkin 登录并选择角色，只适用于支持该登录方式的环境")
                            .disabled(busy || self.little)
                            .on_click(cx.listener(|s, _, w, cx| s.add_local_form(false, w, cx))),
                    )
                    .child(
                        Button::new("add-ms")
                            .primary()
                            .icon(icon(Glyph::Plus))
                            .label("添加微软账号")
                            .tooltip("获取短时设备码并前往微软授权页")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.fresh_password(w, cx);
                                s.start_ms(cx)
                            })),
                    )
            }
            family = family.child(
                actions()
                    .justify_between()
                    .child(
                        row()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if offline {
                                        "离线账号"
                                    } else {
                                        "在线账号"
                                    }),
                            )
                            .child(muted(group.len().to_string(), cx)),
                    )
                    .child(buttons),
            );
            let mut rows = div()
                .border_1()
                .border_color(t.border)
                .rounded(px(7.))
                .overflow_hidden();
            if group.is_empty() {
                rows = rows.border_0().bg(crate::theme::paper(cx)).child(
                    muted(
                        if offline {
                            "还没有保存的离线账号。添加后可按玩家名切换。"
                        } else {
                            "添加微软或 LittleSkin 账号后，可以在这里切换角色。"
                        },
                        cx,
                    )
                    .p_3(),
                )
            } else {
                rows = rows.children(group.iter().map(|a| self.saved_row(a, cx)))
            }
            family = family.child(rows);
            if offline && self.add_offline {
                family = family.child(
                    div()
                        .p_3()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child("离线玩家名")
                        .child(
                            Input::new(&self.name)
                                .aria_label("离线玩家名")
                                .disabled(busy),
                        )
                        .child(muted("换名进入同一个世界，背包和进度可能不同。", cx))
                        .child(
                            actions()
                                .justify_end()
                                .child(
                                    Button::new("cancel-offline")
                                        .ghost()
                                        .label("取消")
                                        .disabled(busy)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.add_offline = false;
                                            cx.notify()
                                        })),
                                )
                                .child(
                                    Button::new("save-offline")
                                        .primary()
                                        .label("添加并设为默认")
                                        .disabled(busy || !self.valid_name(cx))
                                        .on_click(cx.listener(|s, _, _, cx| s.add(cx))),
                                ),
                        ),
                );
            }
            if !offline && self.little {
                family = family.child(
                    div()
                        .p_3()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child("邮箱或角色名")
                        .child(
                            Input::new(&self.user)
                                .aria_label("邮箱或角色名")
                                .disabled(busy),
                        )
                        .child("LittleSkin 密码")
                        .child(
                            Input::new(&self.password)
                                .aria_label("LittleSkin 密码")
                                .disabled(busy),
                        )
                        .child(
                            actions()
                                .justify_end()
                                .child(
                                    Button::new("cancel-little")
                                        .ghost()
                                        .label("取消")
                                        .disabled(busy)
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.little = false;
                                            s.fresh_password(w, cx);
                                            cx.notify()
                                        })),
                                )
                                .child(
                                    Button::new("submit-little")
                                        .primary()
                                        .label(if self.writing {
                                            "正在登录…"
                                        } else {
                                            "登录 LittleSkin"
                                        })
                                        .disabled(
                                            busy || self.user.read(cx).value().trim().is_empty()
                                                || self.password.read(cx).value().is_empty(),
                                        )
                                        .on_click(cx.listener(|s, _, w, cx| s.start_little(w, cx))),
                                ),
                        ),
                );
            }
            d = d.child(family);
        }
        d
    }
    fn device_view(&self, cx: &Context<Self>) -> Div {
        let mut d = div().flex().flex_col().gap_3();
        if self.starting {
            return d
                .child(title("正在获取设备码…"))
                .child(muted("可以返回账号列表；返回后不会继续打开授权网页。", cx));
        }
        let Some(a) = &self.device else {
            return d.child(title("未能开始微软授权")).child(
                actions().child(
                    Button::new("retry-ms-start")
                        .outline()
                        .label("重新授权")
                        .on_click(cx.listener(|s, _, _, cx| s.start_ms(cx))),
                ),
            );
        };
        match a.state {
            AuthState::WaitingForUser => {
                let mut steps = actions();
                for (i, l) in ["已获取设备码", "在微软页面输入代码", "返回启动器完成确认"]
                    .iter()
                    .enumerate()
                {
                    steps = steps.child(
                        div()
                            .text_sm()
                            .text_color(if i == 1 {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(format!("{}　{l}", i + 1)),
                    )
                }
                d = d
                    .child(steps)
                    .child(
                        div()
                            .p_4()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().secondary)
                            .child(muted("本次授权代码", cx))
                            .child(
                                row()
                                    .justify_between()
                                    .child(
                                        div()
                                            .id("ms-code")
                                            .role(Role::Label)
                                            .aria_label(a.user_code.clone())
                                            .text_size(px(26.))
                                            .font_family("Consolas")
                                            .font_weight(FontWeight::BOLD)
                                            .child(a.user_code.clone()),
                                    )
                                    .child(
                                        Button::new("copy-device")
                                            .outline()
                                            .label("复制代码")
                                            .accessibility_label("复制微软授权代码")
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.handoff(true, false, w, cx)
                                            })),
                                    ),
                            )
                            .child(muted(
                                format!(
                                    "有效期约 {} 分钟，实际状态以应用服务为准。",
                                    a.expires_in_seconds.div_ceil(60)
                                ),
                                cx,
                            )),
                    )
                    .child(
                        actions()
                            .child(
                                Button::new("open-device")
                                    .primary()
                                    .label("打开微软授权页")
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.handoff(false, true, w, cx)),
                                    ),
                            )
                            .child(muted(
                                if ylmcl_desktop_host::is_microsoft_device_page(&a.verification_uri)
                                {
                                    a.verification_uri.clone()
                                } else {
                                    "未识别的授权页".into()
                                },
                                cx,
                            )),
                    )
                    .child(muted("完成网页授权后，这里会自动更新。", cx));
            }
            AuthState::Verifying => {
                d = d.child(title("已收到授权，正在确认账号")).child(muted(
                    "正在核对 Minecraft Java 版资格和游戏角色，不用再次输入设备码。",
                    cx,
                ))
            }
            AuthState::Succeeded => {
                d = d.child(title("授权已完成"));
                if let Some(ac) = &a.account {
                    let id = ac.account_id.clone();
                    d = d
                        .child(format!("{} · {}", ac.player_name, ac.player_uuid))
                        .child(
                            actions().child(
                                Button::new("use-ms")
                                    .primary()
                                    .label("使用此账号")
                                    .disabled(self.loading || self.writing)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.edit(Edit::Choose(Some(id.clone())), cx)
                                    })),
                            ),
                        )
                } else {
                    d = d.child(muted("服务没有返回账号摘要，请刷新账号列表核对。", cx))
                }
            }
            failure => {
                d = d
                    .child(title(match failure {
                        AuthState::Rejected => "授权被拒绝",
                        AuthState::Expired => "设备码已过期",
                        AuthState::Cancelled => "授权已取消",
                        _ => "授权未完成",
                    }))
                    .child(muted(
                        a.error
                            .as_ref()
                            .map_or_else(|| "可以开始一次新的授权。".into(), |e| e.message.clone()),
                        cx,
                    ))
                    .child(
                        actions().child(
                            Button::new("retry-ms")
                                .outline()
                                .label("重新授权")
                                .on_click(cx.listener(|s, _, _, cx| s.start_ms(cx))),
                        ),
                    )
            }
        }
        d
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.screen {
            Screen::List => self.accounts_view(cx),
            Screen::Microsoft => self.device_view(cx),
            Screen::Profiles => {
                let mut d = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title("选择 LittleSkin 角色"))
                    .child(muted("选择要添加到启动器的游戏角色。", cx));
                if let Some((_, p)) = &self.profiles {
                    for profile in p {
                        let id = profile.id.clone();
                        d =
                            d.child(
                                Button::new(SharedString::from(format!("profile-{id}")))
                                    .outline()
                                    .justify_start()
                                    .label(profile.name.clone())
                                    .disabled(self.writing)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.choose_profile(id.clone(), cx)
                                    })),
                            )
                    }
                }
                d
            }
        };
        div()
            .w_full()
            .pr(px(20.))
            .pb(px(14.))
            .h(px(((f32::from(w.viewport_size().height) - 44.).min(
                if self.screen == Screen::List
                    && !self.add_offline
                    && !self.little
                    && self
                        .accounts
                        .as_ref()
                        .is_some_and(|a| a.accounts.is_empty())
                {
                    534.
                } else {
                    675.
                },
            ) - 46.)
                .max(80.)))
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("account-scroller")
                    .flex_1()
                    .min_h_0()
                    .pt(px(18.))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.error.clone().map(|e| {
                        div()
                            .id("account-error")
                            .role(Role::Alert)
                            .aria_label(e.clone())
                            .text_color(cx.theme().danger)
                            .child(e)
                    }))
                    .children(self.notice.clone().map(|n| {
                        muted(n.clone(), cx)
                            .id("account-feedback")
                            .role(Role::Status)
                            .aria_label(n)
                    }))
                    .child(body),
            )
            .child(
                actions()
                    .justify_end()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .when(
                        self.device.as_ref().is_some_and(|a| !a.state.is_terminal()),
                        |d| {
                            d.child(
                                Button::new("cancel-device")
                                    .danger()
                                    .label("取消本次授权")
                                    .on_click(cx.listener(|s, _, _, cx| s.cancel_ms(cx))),
                            )
                        },
                    )
                    .child(
                        Button::new("accounts-back")
                            .outline()
                            .label(if self.screen == Screen::List {
                                "关闭"
                            } else {
                                "返回账号列表"
                            })
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, _, w, cx| {
                                if s.screen == Screen::List {
                                    s.leave(cx);
                                    w.close_dialog(cx)
                                } else {
                                    s.reset(w, cx)
                                }
                            })),
                    ),
            )
    }
}
