use super::*;

#[derive(Deserialize)]
struct ExportedHistory {
    destination: PathBuf,
    points: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Editing,
    Choosing,
    Writing,
}

struct HistoryExport {
    binding: Binding,
    owner: WeakEntity<Points>,
    password: Entity<InputState>,
    confirmation: Entity<InputState>,
    phase: Phase,
    error: Option<String>,
}

impl Points {
    pub(super) fn export_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving() || !self.active(cx) {
            return;
        }
        let owner = cx.weak_entity();
        let binding = self.b.clone();
        let form = cx.new(|cx| HistoryExport {
            binding,
            owner,
            password: HistoryExport::input(w, cx),
            confirmation: HistoryExport::input(w, cx),
            phase: Phase::Editing,
            error: None,
        });
        w.open_dialog(cx, move |dlg, _, cx| {
            let dismiss = form.read(cx).phase == Phase::Editing;
            dlg.centered()
                .title("导出加密历史")
                .keyboard(dismiss)
                .overlay_closable(dismiss)
                .close_button(dismiss)
                .child(form.clone())
        });
    }
}

impl HistoryExport {
    fn input(w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| InputState::new(w, cx).masked(true))
    }

    fn choose(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Editing {
            return;
        }
        let password = self.password.read(cx).value().to_string();
        let problem = if password.chars().count() < 16 {
            Some("请使用至少 16 个字符的独立恢复口令。")
        } else if password.len() > 1024
            || password.trim() != password
            || password.chars().any(char::is_control)
        {
            Some("口令过长，或包含首尾空白、控制字符。")
        } else if password.as_str() != self.confirmation.read(cx).value().as_ref() {
            Some("两次输入的口令不一致。")
        } else {
            None
        };
        if let Some(message) = problem {
            self.error = Some(message.into());
            cx.notify();
            return;
        }
        self.error = None;
        self.phase = Phase::Choosing;
        let handle = w.window_handle();
        let binding = self.binding.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择保存加密历史的父目录".into()),
        });
        cx.spawn(async move |view, cx| {
            let selected = picker
                .await
                .map_err(|_| "未能打开保存位置选择器。".to_owned())
                .and_then(|result| result.map_err(|e| e.to_string()))
                .map(|paths| paths.and_then(|all| all.into_iter().next()));
            let result = match selected {
                Ok(Some(parent)) => {
                    let admitted = handle.update(cx, |_, w, cx| {
                        view.update(cx, |s, cx| {
                            if !s.owner.upgrade().is_some_and(|p| p.read(cx).active(cx)) {
                                s.phase = Phase::Editing;
                                cx.notify();
                                return false;
                            }
                            s.phase = Phase::Writing;
                            s.password = Self::input(w, cx);
                            s.confirmation = Self::input(w, cx);
                            cx.notify();
                            true
                        })
                    });
                    if !matches!(admitted, Ok(Ok(true))) {
                        return;
                    }
                    let token = intent();
                    let destination = parent.join(format!("历史回退点-{}", &token[..12]));
                    binding
                        .get::<ExportedHistory>(
                            "exportWorldHistory",
                            json!({
                                "destination": destination,
                                "password": password,
                            }),
                        )
                        .await
                        .map(Some)
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = handle.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.phase = Phase::Editing;
                    match result {
                        Ok(Some(receipt)) => {
                            let _ = s.owner.update(cx, |owner, cx| {
                                owner.notice = Some(Ok(format!(
                                    "已导出并校验 {} 个回退点：{}",
                                    receipt.points,
                                    receipt.destination.display()
                                )));
                                cx.notify();
                            });
                            w.close_dialog(cx);
                        }
                        Ok(None) => {}
                        Err(error) => s.error = Some(error),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for HistoryExport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.phase != Phase::Editing;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(quiet("复制此服务器当前保留的回退点。原仓库和服内文件不会改变，新的回退点也不会自动同步到这份副本。", cx))
            .child(quiet("换电脑后可用 restic 和恢复口令读取。启动器不保存口令；请与仓库分开保管。丢失口令就无法解锁这份副本。", cx))
            .child(div().child(quiet("恢复口令（至少 16 个字符）", cx)).child(
                Input::new(&self.password).aria_label("恢复口令").disabled(busy),
            ))
            .child(div().child(quiet("再次输入恢复口令", cx)).child(
                Input::new(&self.confirmation).aria_label("再次输入恢复口令").disabled(busy),
            ))
            .children(self.error.as_ref().map(|error| {
                div().id("world-history-export-error").role(Role::Alert).text_color(cx.theme().danger).child(error.clone())
            }))
            .children(match self.phase {
                Phase::Editing => None,
                Phase::Choosing => Some("请在系统窗口选择保存位置。"),
                Phase::Writing => Some("正在写入并校验加密副本。服务器会继续运行；这期间取点可能暂时繁忙。"),
            }.map(|status| quiet(status, cx).id("world-history-export-busy").role(Role::Status)))
            .child(row().justify_end()
                .child(Button::new("cancel-world-history").outline().label("取消").disabled(busy)
                    .on_click(|_, w, cx| w.close_dialog(cx)))
                .child(Button::new("choose-world-history").primary().label("选择保存位置…").disabled(busy)
                    .on_click(cx.listener(|s, _, w, cx| s.choose(w, cx)))))
    }
}
