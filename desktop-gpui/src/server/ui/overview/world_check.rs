use super::*;
use gpui_kit::component::{
    WindowExt,
    input::{Textarea, TextareaState},
};

const NOTE_LIMIT: usize = 300;

fn stamp(secs: u64) -> String {
    crate::diagnostics::time(secs.saturating_mul(1000))
}

impl Workspace {
    pub(super) fn trial_run_block(&self, status: &Status, cx: &Context<Self>) -> Div {
        let content = div().w_full().min_w_0().pt_3();
        let run = match &status.trial_evidence {
            Some(Ok(Some(run))) if status.matches_trial_run(run) => run,
            Some(Err(error)) => {
                return content.child(small(format!("暂时读不到试运行记录：{error}"), cx));
            }
            Some(Ok(None)) if status.stopped() => {
                return content.child(small("副本还没有试运行记录。", cx));
            }
            Some(Ok(Some(_))) if status.stopped() => {
                return content.child(small("没有找到最近一次运行对应的记录。", cx));
            }
            _ => return content.child(small("正在等待本次试运行的记录…", cx)),
        };
        let Some(ready) = run.ready_at else {
            return content.child(small(
                format!(
                    "{} 启动 · 未收到这次运行的服务端就绪回执",
                    stamp(run.started_at)
                ),
                cx,
            ));
        };
        let content = content
            .child(pair("就绪回执", stamp(ready), cx))
            .child(pair(
                "进游戏核对",
                run.checked_in_game.as_ref().map_or_else(
                    || "还没有人工核对记录".into(),
                    |check| format!("已记录 · {}", stamp(check.time)),
                ),
                cx,
            ));
        if let Some(check) = &run.checked_in_game {
            content.child(
                div()
                    .min_w_0()
                    .pt_3()
                    .text_sm()
                    .child(SharedString::from(check.note.clone())),
            )
        } else {
            let generation = run.generation.clone();
            content.child(
                div().pt_3().flex().child(
                    Button::new("open-trial-world-check")
                        .outline()
                        .label("记录进游戏核对…")
                        .disabled(self.writing)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.open_trial_world_check(&generation, w, cx)
                        })),
                ),
            )
        }
    }

    fn reviewable_run(&self, id: &str, generation: &str) -> Option<&TrialRun> {
        if self.tab != Tab::Overview
            || !self.is_open()
            || self.writing
            || self.selected.as_deref() != Some(id)
            || self.details.as_ref()?.lineage.is_none()
        {
            return None;
        }
        let status = self.status.as_ref()?;
        let run = status.trial_evidence.as_ref()?.as_ref().ok()?.as_ref()?;
        (status.matches_trial_run(run)
            && run.generation == generation
            && run.ready_at.is_some()
            && run.checked_in_game.is_none())
        .then_some(run)
    }

    fn open_trial_world_check(&self, generation: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.selected_row().filter(|row| row.provider.is_none()) else {
            return;
        };
        let Some(run) = self.reviewable_run(&server.id, generation) else {
            return;
        };
        let when = stamp(run.started_at);
        let caption = server.name.clone();
        let id = server.id.clone();
        let generation = generation.to_owned();
        let data = self.data.clone();
        let rt = self.runtime.clone();
        let owner = cx.weak_entity();
        let window = w.window_handle();
        let form = cx.new(|cx| WorldCheckForm {
            input: cx.new(|cx| TextareaState::new(w, cx).rows(3)),
            id,
            generation,
            caption,
            when,
            data,
            rt,
            owner,
            window,
            saving: false,
            error: None,
        });
        w.open_dialog(cx, move |d, _, cx| {
            let idle = !form.read(cx).saving;
            d.centered()
                .w(px(520.))
                .title("记录进游戏核对")
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(form.clone())
        });
    }
}

struct WorldCheckForm {
    input: Entity<TextareaState>,
    id: String,
    generation: String,
    caption: String,
    when: String,
    data: PathBuf,
    rt: tokio::runtime::Handle,
    owner: WeakEntity<Workspace>,
    window: AnyWindowHandle,
    saving: bool,
    error: Option<String>,
}

impl WorldCheckForm {
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let value = self.input.read(cx).value();
        let note = value.trim();
        if note.is_empty()
            || note.chars().count() > NOTE_LIMIT
            || note.chars().any(|c| c.is_control() && c != '\n')
        {
            self.error = Some("请填写 300 字以内的核对内容。".into());
            cx.notify();
            return;
        }
        if !self.owner.upgrade().is_some_and(|owner| {
            owner
                .read(cx)
                .reviewable_run(&self.id, &self.generation)
                .is_some()
        }) {
            self.error = Some("这次运行已变化或已有核对记录。不会把内容保存到其他运行。".into());
            cx.notify();
            return;
        }
        let data = self.data.clone();
        let id = self.id.clone();
        let generation = self.generation.clone();
        let request = json!({"op":"confirmWorldCheck","id":id,"generation":generation,
            "note":note,"expectUnchecked":true});
        let work = self.rt.spawn_blocking(move || {
            decode::<WorldCheck>(crate::server::request(&data, request)?, "confirmWorldCheck")
        });
        self.saving = true;
        self.error = None;
        let owner = self.owner.clone();
        let window = self.window;
        cx.spawn(async move |form, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let acknowledged = form.update(cx, |s, cx| {
                    s.saving = false;
                    s.error = result.err();
                    cx.notify();
                    s.error.is_none()
                });
                if matches!(acknowledged, Ok(true)) {
                    w.close_dialog(cx);
                }
                let _ = owner.update(cx, |s, cx| {
                    if s.is_open() && s.selected.as_ref() == Some(&id) && s.tab == Tab::Overview {
                        s.read(false, cx);
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for WorldCheckForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(small(
                format!("{} · {} 启动的测试副本", self.caption, self.when),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("在游戏里实际核对了什么")
                    .child(
                        Textarea::new(&self.input)
                            .aria_label("在游戏里实际核对了什么")
                            .disabled(self.saving),
                    )
                    .child(small(
                        "最多 300 字。只记录你的核对结果，不会更改世界或正式服。",
                        cx,
                    )),
            )
            .children(self.error.as_ref().map(|e| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone())
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-trial-world-check")
                            .outline()
                            .label("取消")
                            .disabled(self.saving)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-trial-world-check")
                            .primary()
                            .label(if self.saving {
                                "正在保存…"
                            } else {
                                "保存核对记录"
                            })
                            .disabled(self.saving)
                            .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                    ),
            )
    }
}

#[cfg(all(test, windows, feature = "headless-ui"))]
#[path = "world_check_test.rs"]
mod tests;
