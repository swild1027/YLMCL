//! Diagnostic samples and handover drafts are pinned to the local server
//! that opened them. Export writes only the explicitly reviewed text.
use crate::server::workshop::Binding;
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    status: Observed,
    working_set_bytes: Option<u64>,
    has_baseline: bool,
    messages: Vec<String>,
    attempt: Option<Attempt>,
}

#[derive(Deserialize)]
struct Observed {
    state: String,
    pid: Option<u32>,
}

#[derive(Deserialize)]
struct Attempt {
    generation: String,
    stage: String,
    failed: bool,
    changed: Vec<String>,
}

fn stage(stage: &str) -> &str {
    match stage {
        "validating_instance" => "核对实例",
        "resolving_target" => "解析核心",
        "selecting_java" => "核对 Java",
        "preparing_logs" => "准备日志",
        "starting_process" => "创建进程",
        "process_started" => "已创建受管进程",
        other => other,
    }
}

#[derive(Clone, Copy)]
enum Work {
    Sample,
    Spark,
}

pub(super) struct Panel {
    target: Binding,
    sample: Option<Sample>,
    spark: crate::disclosure::Disclosure,
    work: Option<Work>,
    feedback: Option<Result<String, String>>,
}

impl Panel {
    pub(super) fn new(target: Binding) -> Self {
        Self {
            target,
            sample: None,
            spark: Default::default(),
            work: None,
            feedback: None,
        }
    }

    fn run(&mut self, work: Work, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.work = Some(work);
        self.feedback = None;
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = match work {
                Work::Sample => target.get::<Sample>("diagnose", json!({})).await.map(Some),
                Work::Spark => match target.clone().get::<Value>("status",json!({})).await {
                    Ok(status) if status["state"]=="running"=>target
                        .get::<Value>("command", json!({"line":"spark profiler info","generation":status["generation"]}))
                        .await.map(|_|None),
                    Ok(_)=>Err("请等服务器就绪后再查询。".into()),
                    Err(e)=>Err(e),
                },
            };
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                match result {
                    Ok(Some(sample)) => s.sample = Some(sample),
                    Ok(None) => {
                        s.feedback =
                            Some(Ok("已发送状态查询。插件是否可用，请看本次终端回执。".into()))
                    }
                    Err(e) => s.feedback = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn preview(&self, w: &mut Window, cx: &mut Context<Self>) {
        let target = self.target.clone();
        let title = format!("{} · 交接说明", target.caption());
        let dialog = cx.new(|cx| {
            let mut draft = Draft {
                target,
                text: cx.new(|cx| TextareaState::new(w, cx).rows(10)),
                ready: false,
                busy: false,
                feedback: None,
            };
            draft.load(w, cx);
            draft
        });
        w.open_dialog(cx, move |d, w, cx| {
            let idle = !dialog.read(cx).busy;
            d.title(title.clone())
                .centered()
                .w((w.viewport_size().width - px(36.)).min(px(720.)))
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(dialog.clone())
        });
    }
}

fn quiet(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}

fn feedback(r: &Result<String, String>, cx: &App) -> impl IntoElement {
    let (color, value) = match r {
        Ok(s) => (cx.theme().muted_foreground, s),
        Err(e) => (cx.theme().danger, e),
    };
    div()
        .id("operator-report-feedback")
        .aria_label(value.clone())
        .test_support()
        .text_sm()
        .text_color(color)
        .child(value.clone())
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.work.is_some();
        crate::ui::column().gap_2()
        .child(crate::ui::row().child(crate::ui::section("交接与诊断"))
            .child(crate::ui::explain("handoff-scope","交接说明","交接前先查看这台服务器的状态、待办与维护记录。","诊断采样和交接说明独立进行。一次采样只代表当时的状态，不能单凭 TPS 判断卡顿原因。",cx)))
            .child(div().flex().flex_wrap().gap_2()
                .child(Button::new("preview-operator-handoff").outline().label("预览交接说明")
                    .on_click(cx.listener(|s, _, w, cx| s.preview(w, cx))))
                .child(Button::new("sample-operator-diagnostics").outline()
                    .label(if matches!(self.work, Some(Work::Sample)) { "正在采样…" } else { "采样并对比上次正常运行" })
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.run(Work::Sample, cx)))))
            .children(self.sample.as_ref().map(|sample| sample_view(sample, cx)))
            .child(self.spark.button("operator-spark", "用 spark 进一步定位卡顿", w, cx)
                .aria_expanded(self.spark.open())
                .on_click(cx.listener(|s, _, _, cx| {
                    s.spark.toggle(cx.reduce_motion());
                    cx.notify();
                })))
            .when(self.spark.open(), |d| d
                .child(quiet("只发送状态查询，不安装插件、不启动采样或上传报告。TPS 偏低不能单独归因于某个插件。", cx))
                .child(div().child(Button::new("query-spark-status").outline().label("查询 spark 状态")
                    .disabled(busy).on_click(cx.listener(|s, _, _, cx| s.run(Work::Spark, cx)))))
                .child(quiet("需要采样时，可在终端手动输入 spark profiler start。结束时用 spark profiler stop --save-to-file 只保存本地文件。", cx)))
            .children(self.feedback.as_ref().map(|r| feedback(r, cx)))
    }
}

fn sample_view(sample: &Sample, cx: &App) -> impl IntoElement {
    let process = match (&*sample.status.state, sample.status.pid) {
        (_, Some(pid)) => format!("进程 PID {pid}"),
        ("stopped" | "failed", None) => "采样时没有运行中的 JVM".into(),
        _ => "采样时未取得进程 PID".into(),
    };
    let memory = sample.working_set_bytes.map_or_else(
        || "未取得 JVM 工作集".into(),
        |bytes| format!("JVM 工作集 {:.1} MiB", bytes as f64 / 1_048_576.),
    );
    let summary = if sample.has_baseline {
        "与上次正常运行相比新增的警告和错误"
    } else {
        "尚无正常停服基线，以下是本次警告和错误"
    };
    div()
        .id("operator-diagnostic-sample")
        .aria_label(summary)
        .test_support()
        .flex()
        .flex_col()
        .gap_2()
        .rounded(px(8.))
        .border_1()
        .border_color(cx.theme().border)
        .p_3()
        .child(quiet(format!("本次采样 · {process} · {memory}"), cx))
        .children(sample.attempt.as_ref().map(|a| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(quiet(
                    format!(
                        "启动记录 {}：{}{}",
                        a.generation,
                        stage(&a.stage),
                        if a.failed {
                            "（启动返回错误）"
                        } else {
                            ""
                        }
                    ),
                    cx,
                ))
                .when(!a.changed.is_empty(), |d| {
                    d.child(quiet(
                        format!("环境变化：{}。变化不等于病因。", a.changed.join("、")),
                        cx,
                    ))
                })
        }))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(summary))
        .when(sample.messages.is_empty(), |d| {
            d.child(quiet("没有可列出的警告或错误。", cx))
        })
        .children(
            sample
                .messages
                .iter()
                .map(|message| div().min_w_0().text_sm().child(message.clone())),
        )
}

struct Draft {
    target: Binding,
    text: Entity<TextareaState>,
    ready: bool,
    busy: bool,
    feedback: Option<Result<String, String>>,
}

#[derive(Deserialize)]
struct Saved {
    path: PathBuf,
}

impl Draft {
    fn load(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.feedback = None;
        let window = w.window_handle();
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = target.get::<String>("previewHandoff", json!({})).await;
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(text) => {
                            s.text.update(cx, |field, cx| field.set_value(text, w, cx));
                            s.ready = true;
                        }
                        Err(e) => s.feedback = Some(Err(e)),
                    }
                    cx.refresh_windows();
                    cx.notify();
                })
            });
        })
        .detach();
        cx.refresh_windows();
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.ready {
            return;
        }
        let text = self.text.read(cx).value().to_string();
        if text.trim().is_empty() {
            self.feedback = Some(Err("请保留要交接的正文。".into()));
            cx.notify();
            return;
        }
        let profile = self.target.profile();
        let directory = profile.parent().unwrap_or(profile);
        let picker = cx.prompt_for_new_path(directory, Some("YLMCL-交接说明.txt"));
        let target = self.target.clone();
        self.busy = true;
        self.feedback = None;
        cx.spawn(async move |view, cx| {
            let path = picker
                .await
                .map_err(|e| e.to_string())
                .and_then(|path| path.map_err(|e| e.to_string()));
            let result = match path {
                Ok(Some(mut destination)) => {
                    if view.upgrade().is_none() {
                        return;
                    }
                    if destination.extension().is_none() {
                        destination.set_extension("txt");
                    }
                    target
                        .get::<Saved>(
                            "handoff",
                            json!({ "destination": destination, "text": text }),
                        )
                        .await
                        .map(Some)
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.feedback = match result {
                    Ok(Some(saved)) => Some(Ok(format!("已保存到 {}", saved.path.display()))),
                    Ok(None) => None,
                    Err(e) => Some(Err(e)),
                };
                cx.refresh_windows();
                cx.notify();
            });
        })
        .detach();
        cx.refresh_windows();
        cx.notify();
    }
}

impl Render for Draft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_3()
            .child(quiet("正文来自本机记录。可先删减不适合分享的内容；选择新文件后才会导出，不会覆盖已有文件。", cx))
            .when(self.ready, |d| d.child(Textarea::new(&self.text).aria_label("可删减交接正文").disabled(self.busy)))
            .when(!self.ready && self.busy, |d| d.child(quiet("正在生成交接说明…", cx)))
            .children(self.feedback.as_ref().map(|r| feedback(r, cx)))
            .child(div().flex().justify_end().gap_2()
                .child(Button::new("close-operator-handoff").ghost().label("关闭").disabled(self.busy)
                    .on_click(|_, w, cx| w.close_dialog(cx)))
                .when(self.ready, |row| row.child(Button::new("export-operator-handoff").primary()
                    .label("导出交接说明…").disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.export(cx)))))
                .when(!self.ready && !self.busy, |row| row.child(Button::new("retry-operator-handoff")
                    .outline().label("重新预览").on_click(cx.listener(|s, _, w, cx| s.load(w, cx)))))
            )
    }
}
