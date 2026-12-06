//! Persisted task facts and the sampled transient job stream have different
//! lifetimes. Keep at most 200 observations for the inspected execution.
use super::*;
use std::{collections::VecDeque, sync::Mutex};
use ylmcl_app::JobEvent;
use ylmcl_contract::{JobEventDto, JobOutcomeDto};
#[derive(Default)]
pub(super) struct Log {
    execution: String,
    buffer: Arc<Mutex<VecDeque<String>>>,
    worker: Option<tokio::task::JoinHandle<()>>,
    pub fold: crate::disclosure::Disclosure,
}
impl Drop for Log {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Log {
    pub fn stop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.abort()
        }
    }
    pub fn bind(&mut self, snap: &Snapshot, svc: Arc<AppService>, rt: &Handle) {
        if self.execution == snap.execution_id {
            if !matches!(
                snap.state,
                State::Running | State::Paused | State::Cancelling
            ) {
                self.stop()
            }
            return;
        }
        self.stop();
        self.execution = snap.execution_id.clone();
        self.buffer = Arc::new(Default::default());
        self.fold = Default::default();
        if !matches!(
            snap.state,
            State::Running | State::Paused | State::Cancelling
        ) {
            return;
        }
        let id = snap.task_id.clone();
        let buffer = self.buffer.clone();
        let mut events = svc.subscribe();
        self.worker = Some(rt.spawn(async move {
            loop {
                use tokio::sync::broadcast::error::RecvError::*;
                let (line, end) = match events.recv().await {
                    Err(Closed) => break,
                    Err(Lagged(n)) => (format!("采样跳过 {n} 条中间事件。"), false),
                    Ok(e) => {
                        let owner = match &e {
                            JobEvent::Progress { job_id, .. }
                            | JobEvent::ProgressDropped { job_id, .. }
                            | JobEvent::Finished { job_id, .. } => job_id,
                        };
                        if owner != &id {
                            continue;
                        }
                        match svc.job_event_dto(&e) {
                            JobEventDto::Progress { event, .. } => {
                                let k = event["event"].as_str().unwrap_or("progress");
                                (
                                    if k == "installer_step" {
                                        format!(
                                            "步骤 {} / {} · {} · {}",
                                            event["index"].as_u64().unwrap_or(0),
                                            event["total"].as_u64().unwrap_or(0),
                                            event["tool"].as_str().unwrap_or("安装器工具"),
                                            if event["ran"] == true {
                                                "已运行"
                                            } else {
                                                "已跳过（产物有效）"
                                            }
                                        )
                                    } else {
                                        k.into()
                                    },
                                    false,
                                )
                            }
                            JobEventDto::ProgressDropped { dropped, .. } => {
                                (format!("丢弃了 {dropped} 条中间进度（有界采样）"), false)
                            }
                            JobEventDto::Finished { outcome, .. } => (
                                match outcome {
                                    JobOutcomeDto::Succeeded { .. } => "已提交".into(),
                                    JobOutcomeDto::Cancelled => "已取消".into(),
                                    JobOutcomeDto::Failed { error } => {
                                        format!("失败：{}", error.message)
                                    }
                                },
                                true,
                            ),
                        }
                    }
                };
                {
                    let mut lines = buffer.lock().expect("event tail lock");
                    if lines.len() >= 200 {
                        lines.pop_front();
                    }
                    lines.push_back(line);
                }
                if end {
                    break;
                }
            }
        }))
    }
    pub fn panel(&self, w: &Window, cx: &Context<Transfers>) -> Div {
        let mut d = div().flex().flex_col().gap_2().child(
            self.fold
                .button("sampled-job-log", "技术日志", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.log.fold.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if self.fold.open() {
            let rows = self.buffer.lock().expect("event tail lock");
            if rows.is_empty() {
                d = d.child("当前没有已采集的事件。重开任务可查看持久状态，但不会重放旧日志。")
            } else {
                d = d.child(
                    div()
                        .id("event-log")
                        .max_h(px(205.))
                        .overflow_y_scroll()
                        .text_sm()
                        .children(rows.iter().map(|s| div().child(s.clone()))),
                )
            }
        }
        d
    }
}
