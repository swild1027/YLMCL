use super::*;

#[derive(Deserialize)]
struct RecoveryKey {
    id: String,
    created: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    repository: Option<PathBuf>,
    keys: Vec<RecoveryKey>,
}

enum Command {
    Load,
    Add(String),
    Revoke(String),
}

struct RecoveryKeys {
    binding: Binding,
    status: Option<Status>,
    password: Entity<InputState>,
    confirmation: Entity<InputState>,
    revoke: Option<String>,
    pending: bool,
    notice: Option<Result<String, String>>,
}

impl Points {
    pub(super) fn manage_recovery_keys(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving() || !self.active(cx) {
            return;
        }
        let binding = self.b.clone();
        let form = cx.new(|cx| RecoveryKeys {
            binding,
            status: None,
            password: RecoveryKeys::input(w, cx),
            confirmation: RecoveryKeys::input(w, cx),
            revoke: None,
            pending: false,
            notice: None,
        });
        form.update(cx, |s, cx| s.request(Command::Load, cx));
        w.open_dialog(cx, move |dialog, _, cx| {
            let dismiss = !form.read(cx).pending;
            dialog
                .centered()
                .title("原仓库恢复口令")
                .keyboard(dismiss)
                .overlay_closable(dismiss)
                .close_button(dismiss)
                .child(form.clone())
        });
    }
}

impl RecoveryKeys {
    fn input(w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| InputState::new(w, cx).masked(true))
    }

    fn add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        if password.chars().count() < 16
            || password.as_str() != self.confirmation.read(cx).value().as_ref()
        {
            self.notice = Some(Err("请两次输入相同的恢复口令，至少 16 个字符。".into()));
            cx.notify();
            return;
        }
        self.password = Self::input(w, cx);
        self.confirmation = Self::input(w, cx);
        self.request(Command::Add(password), cx);
    }

    fn request(&mut self, action: Command, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.notice = None;
        let binding = self.binding.clone();
        cx.spawn(async move |view, cx| {
            let outcome = match action {
                Command::Load => Ok(None),
                Command::Add(password) => binding
                    .clone()
                    .get::<Value>("addWorldHistoryRecoveryKey", json!({"password":password}))
                    .await
                    .map(|_| Some("恢复口令已添加并验证。请另行保存口令。")),
                Command::Revoke(key) => binding
                    .clone()
                    .get::<Value>("removeWorldHistoryRecoveryKey", json!({"key":key}))
                    .await
                    .map(|_| Some("已撤销选定口令，回退点未删除。")),
            };
            let status = binding
                .get::<Status>("worldHistoryRecoveryKeys", json!({}))
                .await;
            let _ = view.update(cx, |s, cx| {
                s.pending = false;
                s.revoke = None;
                s.notice = match (&status, outcome) {
                    (_, Err(e)) => Some(Err(e)),
                    (Err(e), Ok(Some(done))) => Some(Err(format!("{done} 列表未刷新：{e}"))),
                    (Err(e), Ok(None)) => Some(Err(e.clone())),
                    (Ok(_), Ok(msg)) => msg.map(|m| Ok(m.into())),
                };
                s.status = status.ok();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for RecoveryKeys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .status
            .as_ref()
            .map(|s| s.keys.as_slice())
            .unwrap_or_default();
        let repository = self.status.as_ref().and_then(|s| s.repository.clone());
        let enabled = !self.pending && self.status.is_some();
        let mut list = div()
            .id("recovery-keys")
            .flex()
            .flex_col()
            .gap_2()
            .max_h(rems(9.))
            .overflow_y_scroll();
        for key in rows {
            let id = key.id.clone();
            let short = id.chars().take(12).collect::<String>();
            let created = key
                .created
                .as_deref()
                .and_then(|s| s.split('T').next())
                .unwrap_or("日期未知");
            list = list.child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(quiet(format!("{created} · {short}"), cx))
                    .child(
                        Button::new(SharedString::from(format!("choose-recovery-revoke-{id}")))
                            .ghost()
                            .label("撤销…")
                            .accessibility_label(format!("撤销口令 {short}"))
                            .disabled(!enabled)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.revoke = Some(id.clone());
                                cx.notify();
                            })),
                    ),
            );
        }
        let intro = div().flex().flex_col().gap_3()
            .child(quiet("口令可以解锁原仓库内现有和将来新增的历史。它不会复制仓库，也不会替你保存口令；请把完整仓库和口令分开保管。", cx))
            .child(quiet("平时仍由当前 Windows 账户自动打开。新增或撤销口令不改变在线取点开关，也不删除历史。", cx))
            .child(message(&self.notice, cx))
            .when(self.pending, |d| d.child(quiet("正在核对原仓库的恢复凭据…", cx).id("recovery-keys-busy").role(Role::Status)));
        if let Some(chosen) = self.revoke.clone() {
            let short = chosen.chars().take(12).collect::<String>();
            return intro.child(quiet(format!("撤销口令 {short}？不会删除回退点，也不会改变已复制仓库的口令。更换口令时，先确认新口令可用。"), cx))
                .child(row().justify_end()
                    .child(Button::new("cancel-recovery-revoke").outline().label("取消")
                        .on_click(cx.listener(|s, _, _, cx| { s.revoke = None; cx.notify(); })))
                    .child(Button::new("confirm-recovery-revoke").danger().label("撤销选定口令").disabled(!enabled)
                        .on_click(cx.listener(move |s, _, _, cx| s.request(Command::Revoke(chosen.clone()), cx)))))
                .into_any_element();
        }
        intro
            .when(enabled && rows.is_empty(), |d| {
                d.child(quiet("尚未设置由 YLMCL 管理的独立恢复口令。", cx))
            })
            .child(list)
            .child(
                div().child(quiet("新增口令（至少 16 个字符）", cx)).child(
                    Input::new(&self.password)
                        .aria_label("新增恢复口令")
                        .disabled(!enabled),
                ),
            )
            .child(
                div().child(quiet("再次输入口令", cx)).child(
                    Input::new(&self.confirmation)
                        .aria_label("确认新增恢复口令")
                        .disabled(!enabled),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_end()
                    .children(repository.map(|path| {
                        Button::new("reveal-recovery-repository")
                            .ghost()
                            .label("定位仓库")
                            .on_click(move |_, _, cx| cx.reveal_path(&path))
                    }))
                    .child(
                        Button::new("refresh-recovery-keys")
                            .ghost()
                            .label("刷新")
                            .disabled(self.pending)
                            .on_click(cx.listener(|s, _, _, cx| s.request(Command::Load, cx))),
                    )
                    .child(
                        Button::new("add-recovery-key")
                            .primary()
                            .label("添加恢复口令")
                            .disabled(!enabled)
                            .on_click(cx.listener(|s, _, w, cx| s.add(w, cx))),
                    ),
            )
            .into_any_element()
    }
}
