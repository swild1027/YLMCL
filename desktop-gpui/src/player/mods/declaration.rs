use super::*;
use gpui_kit::component::input::{Textarea, TextareaState};
use ylmcl_contract::player::MultiplayerReport;

struct Check {
    id: String,
    service: Arc<AppService>,
    runtime: Handle,
    text: Entity<TextareaState>,
    checking: bool,
    report: Option<Arc<MultiplayerReport>>,
    error: Option<String>,
    _input: Subscription,
}

impl ModDesk {
    pub(super) fn open_declaration_check(&self, w: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.new(|cx| {
            let text = cx.new(|cx| TextareaState::new(w, cx).rows(6));
            let input = cx.subscribe(&text, |s: &mut Check, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    s.report = None;
                    s.error = None;
                    cx.notify();
                }
            });
            Check {
                id: self.id.clone(),
                service: self.service.clone(),
                runtime: self.runtime.clone(),
                text,
                checking: false,
                report: None,
                error: None,
                _input: input,
            }
        });
        w.open_dialog(cx, move |dialog, _, _| {
            dialog
                .centered()
                .w(px(640.))
                .title("核对入服声明")
                .child(panel.clone())
        });
    }
}

impl Check {
    fn read(&mut self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value();
        if self.checking || text.trim().is_empty() {
            return;
        }
        self.checking = true;
        self.report = None;
        self.error = None;
        let service = self.service.clone();
        let id = self.id.clone();
        let work = self.runtime.spawn_blocking(move || {
            service
                .check_server_declaration(&id, &text)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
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

fn lines(
    section: &'static str,
    caption: &'static str,
    report: Arc<MultiplayerReport>,
    entries: fn(&MultiplayerReport) -> &[String],
    cx: &App,
) -> Option<Div> {
    let count = entries(&report).len();
    if count == 0 {
        return None;
    }
    let label = format!("{caption} · {count}");
    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(SharedString::from(format!("{section}-count")))
                    .role(Role::Status)
                    .aria_label(label.clone())
                    .test_support()
                    .text_size(px(13.))
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(
                uniform_list(section, count, move |range, _, _| {
                    range
                        .map(|i| {
                            div()
                                .h(px(25.))
                                .text_sm()
                                .truncate()
                                .child(entries(&report)[i].clone())
                        })
                        .collect::<Vec<_>>()
                })
                .h(px((count as f32 * 25.).min(135.)))
                .w_full(),
            ),
    )
}

impl Render for Check {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div().flex().flex_col().gap_3()
            .child(div().text_sm().text_color(cx.theme().muted_foreground)
                .child("粘贴服主分享的声明。按当前实例的已启用 Mod 核对，不下载安装，也不修改文件。"))
            .child(Textarea::new(&self.text).aria_label("粘贴服主入服声明").disabled(self.checking))
            .child(div().flex().justify_end().child(Button::new("compare-player-server-rules").primary()
                .label(if self.checking { "正在核对…" } else { "核对此实例" })
                .disabled(self.checking || self.text.read(cx).value().trim().is_empty())
                .on_click(cx.listener(|s, _, _, cx| s.read(cx)))));
        if let Some(error) = &self.error {
            content = content.child(
                div()
                    .id("player-server-rule-error")
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .test_support()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        if let Some(report) = &self.report {
            let summary = format!(
                "满足 {} 项 · 不代表已实际连服",
                report.declarations_satisfied.len()
            );
            content = content
                .child(
                    div()
                        .id("player-server-rule-summary")
                        .role(Role::Status)
                        .aria_label(summary.clone())
                        .test_support()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(summary),
                )
                .children(lines(
                    "player-server-rule-changes",
                    "需要变更",
                    report.clone(),
                    |v| &v.required_changes,
                    cx,
                ))
                .children(lines(
                    "player-server-rule-unknown",
                    "依据不足",
                    report.clone(),
                    |v| &v.unknown,
                    cx,
                ))
                .children(lines(
                    "player-server-rule-client",
                    "保留的客户端内容",
                    report.clone(),
                    |v| &v.retained_client_only,
                    cx,
                ));
        }
        content
    }
}
