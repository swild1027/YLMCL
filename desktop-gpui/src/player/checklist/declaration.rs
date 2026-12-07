use super::*;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use ylmcl_contract::player::MultiplayerReport;

pub(super) struct Check {
    target: Target,
    text: Entity<TextareaState>,
    checking: bool,
    report: Option<Arc<MultiplayerReport>>,
    error: Option<String>,
    _input: Subscription,
}

impl Check {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| TextareaState::new(w, cx).rows(6));
        let input = cx.subscribe(&text, |s: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.report = None;
                s.error = None;
                cx.notify();
            }
        });
        Self {
            target,
            text,
            checking: false,
            report: None,
            error: None,
            _input: input,
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value();
        if self.checking || text.trim().is_empty() {
            return;
        }
        self.checking = true;
        self.report = None;
        self.error = None;
        let t = self.target.clone();
        let work = t.files.clone().run(move || {
            t.service
                .check_server_declaration(&t.id, &text)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(report) => s.report = Some(Arc::new(report)),
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Check {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(small(
                "粘贴服主分享的声明。只核对当前实例的已启用 Mod，不下载安装或修改文件。",
                cx,
            ))
            .child(
                Textarea::new(&self.text)
                    .aria_label("粘贴服主入服声明")
                    .disabled(self.checking),
            )
            .child(
                actions().justify_end().child(
                    Button::new("compare-player-server-rules")
                        .primary()
                        .label(if self.checking {
                            "正在核对…"
                        } else {
                            "核对此实例"
                        })
                        .disabled(self.checking || self.text.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|s, _, _, cx| s.read(cx))),
                ),
            );
        if let Some(error) = &self.error {
            content = content.child(status("player-server-rule-error", error.clone(), true, cx));
        }
        if let Some(report) = &self.report {
            let summary = format!(
                "满足 {} 项 · 不代表已实际连服",
                report.declarations_satisfied.len()
            );
            content = content
                .child(status("player-server-rule-summary", summary, false, cx))
                .children(lines(
                    "player-server-rule-changes",
                    format!("需要变更 · {}", report.required_changes.len()),
                    report.clone(),
                    |v| &v.required_changes,
                    cx,
                ))
                .children(lines(
                    "player-server-rule-unknown",
                    format!("依据不足 · {}", report.unknown.len()),
                    report.clone(),
                    |v| &v.unknown,
                    cx,
                ))
                .children(lines(
                    "player-server-rule-client",
                    format!("保留的客户端内容 · {}", report.retained_client_only.len()),
                    report.clone(),
                    |v| &v.retained_client_only,
                    cx,
                ));
        }
        content
    }
}
