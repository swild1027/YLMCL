use super::*;
use std::collections::HashSet;
use ylmcl_desktop_host::suite_creation::{Phase, Status};

#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;

#[derive(Default)]
pub(super) struct Tasks {
    rows: Option<Vec<Job>>,
    issue: Option<String>,
    announced: HashSet<String>,
}

#[derive(Deserialize, PartialEq)]
struct Job {
    id: String,
    attempt: u64,
    started: u64,
    input: InputFact,
    status: Status,
    phase: Phase,
    bytes: Option<(u64, Option<u64>)>,
    error: Option<String>,
    actions: Vec<Action>,
    result: Option<Registered>,
}

#[derive(Deserialize, PartialEq)]
struct InputFact {
    kind: Option<String>,
    pack: Option<PackRef>,
    version: String,
    #[serde(default)]
    title: String,
}

#[derive(Deserialize, PartialEq)]
struct PackRef {
    project_id: String,
}

#[derive(Deserialize, PartialEq)]
struct Registered {
    id: String,
    name: String,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Pause,
    Resume,
    Stop,
    Retry,
}

impl Action {
    fn label(self, phase: Phase) -> &'static str {
        match self {
            Self::Pause => "暂停下载",
            Self::Resume => "继续下载",
            Self::Stop if matches!(phase, Phase::Installer | Phase::Extract) => {
                "当前步骤结束后停止"
            }
            Self::Stop => "停止创建",
            Self::Retry => "继续创建",
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Stop => "stop",
            Self::Retry => "retry",
        }
    }
}

impl Job {
    fn label(&self) -> &'static str {
        match self.status {
            Status::Running => "进行中",
            Status::Pausing => "正在暂停",
            Status::Paused => "下载已暂停",
            Status::Stopping => "正在停止",
            Status::Stopped => "已停止",
            Status::Interrupted => "上次创建中断",
            Status::Failed => "创建未完成",
            Status::Done => "已创建",
        }
    }

    fn phase_label(&self) -> &'static str {
        match self.phase {
            Phase::Resolve => "核对版本与来源",
            Phase::Java => "准备 Java",
            Phase::Handoff => "连接服主管理器",
            Phase::Core => "下载服务端核心",
            Phase::Archive => "下载整合包材料",
            Phase::Mods => "下载服务端模组",
            Phase::Extract => "展开或整理文件",
            Phase::LoaderDownload => "下载加载器安装器",
            Phase::Installer => "运行加载器安装器",
            Phase::Publish => "保存目录并登记服务器",
        }
    }

    fn guidance(&self) -> &'static str {
        match (self.status, self.phase) {
            (Status::Done, _) => "已登记到「我的服务器」，尚未替你开服。",
            (Status::Interrupted | Status::Failed | Status::Stopped, Phase::Publish) => {
                "目录可能已经保存；继续时先核对登记，不重复创建。"
            }
            (Status::Interrupted | Status::Failed | Status::Stopped, _) => {
                "可用原来的选择继续创建。已准备好的 Java 和已校验的缓存可复用，未完成的步骤会重做。"
            }
            (Status::Pausing, _) => "已请求暂停，等待下载器停在可继续的位置。",
            (Status::Paused, _) => "可继续下载，也可停止这次创建，之后从这里重新开始。",
            (_, Phase::Publish) => "正在完成目录保存和登记，这一步不能中断。",
            (Status::Stopping, Phase::Extract | Phase::Installer) => {
                "当前步骤结束后停止，不会强杀写入或安装进程。"
            }
            (Status::Stopping, _) => "正在安全结束并释放临时文件。",
            (_, Phase::Extract | Phase::Installer) => "可请求停止，在下一个安全步骤生效。",
            (_, Phase::Java) => "优先使用本机合适的 Java。停止不会移除已经安装的 Java。",
            _ => "可离开此页。需要时回到「建服任务」查看结果。",
        }
    }
}

impl Intake {
    pub(super) fn refresh_tasks(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let (service, data) = (self.service.clone(), self.data.clone());
        self.load(
            async move {
                decode::<Vec<Job>>(
                    suite_creation::handle(service, data, json!({"op":"creationList"})).await?,
                    "creationList",
                )
            },
            |s, result, _, cx| s.accept_tasks(result, cx),
            cx,
        );
    }

    fn accept_tasks(&mut self, result: Result<Vec<Job>, String>, cx: &mut Context<Self>) {
        let (changed, live) = match result {
            Ok(rows) => {
                let old_issue = self.tasks.issue.take();
                let changed = self.tasks.rows.as_ref() != Some(&rows) || old_issue.is_some();
                let live = rows.iter().any(|job| job.status.live());
                if changed {
                    let done: Vec<String> = rows
                        .iter()
                        .filter(|row| row.status == Status::Done)
                        .filter_map(|row| row.result.as_ref())
                        .filter(|row| self.tasks.announced.insert(row.id.clone()))
                        .map(|row| row.id.clone())
                        .collect();
                    if !done.is_empty() {
                        let owner = self.owner.clone();
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if s.is_open()
                                    && s.tab == Tab::Tasks
                                    && !s.writing
                                    && done
                                        .iter()
                                        .any(|id| !s.rows.iter().any(|row| &row.id == id))
                                {
                                    s.reload_fleet(s.selected.clone(), cx);
                                }
                            });
                        });
                    }
                    self.tasks.rows = Some(rows);
                }
                (changed, live)
            }
            Err(e) => {
                let changed = self.tasks.issue.as_ref() != Some(&e);
                self.tasks.issue = Some(e);
                let live = self
                    .tasks
                    .rows
                    .as_ref()
                    .is_some_and(|rows| rows.iter().any(|j| j.status.live()));
                (changed, live)
            }
        };
        if changed {
            cx.notify();
        }
        if live {
            let delay = if self.tasks.issue.is_some() {
                2500
            } else {
                750
            };
            let timer = cx.background_executor().timer(Duration::from_millis(delay));
            self.timer = Some(cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |s, cx| {
                    if s.page == Some(Page::Tasks) {
                        s.refresh_tasks(cx);
                    }
                });
            }));
        }
    }

    pub(super) fn task_view(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(subtitle("本机创建记录"))
                .child(
                    Button::new("refresh-builds")
                        .outline()
                        .label("刷新")
                        .disabled(self.writing)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.issue = None;
                            s.refresh_tasks(cx);
                            cx.notify();
                        })),
                ),
        );
        if let Some(issue) = &self.tasks.issue {
            body = body.child(error("creation-list-issue", issue, cx));
        }
        match self.tasks.rows.as_deref() {
            None if self.tasks.issue.is_none() => body.child(hint("正在读取建服任务…", cx)),
            Some([]) => body.child(
                panel(cx).child(
                    crate::ui::row()
                        .gap_4()
                        .child(
                            img(crate::art::island(0))
                                .size(px(89.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            crate::ui::column()
                                .flex_1()
                                .gap_1()
                                .child(subtitle("还没有建服任务"))
                                .child(hint(
                                    "创建原版、Paper 或整合包服务器后，在这里查看进度和结果。",
                                    cx,
                                )),
                        )
                        .child(
                            Button::new("task-new")
                                .primary()
                                .icon(crate::ui::icon(Glyph::Plus))
                                .h(px(40.))
                                .label("新建服务端")
                                .on_click(cx.listener(|s, _, _, cx| s.go(Tab::Create, cx))),
                        ),
                ),
            ),
            Some(rows) => body.children(rows.iter().map(|j| self.job_entry(j, cx))),
            _ => body,
        }
    }

    fn job_entry(&self, job: &Job, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let start = i64::try_from(job.started)
            .ok()
            .filter(|t| *t > 0)
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map(|d| {
                format!(
                    "{} · ",
                    d.with_timezone(&chrono::Local).format("%m/%d %H:%M")
                )
            })
            .unwrap_or_default();
        let label = if !job.input.title.is_empty() {
            &job.input.title
        } else if let Some(pack) = &job.input.pack {
            job.result
                .as_ref()
                .map_or(pack.project_id.as_str(), |r| &r.name)
        } else if job.input.kind.as_deref() == Some("Vanilla") {
            "原版"
        } else {
            job.input.kind.as_deref().unwrap_or("服务端")
        };
        let mut actions = div().flex().flex_wrap().gap_2();
        for action in job.actions.iter().copied() {
            let id = job.id.clone();
            let attempt = job.attempt;
            let b = Button::new(SharedString::from(format!("{}:{id}:{attempt}", action.wire())))
                .label(action.label(job.phase))
                .disabled(self.writing)
                .on_click(cx.listener(move |s, _, _, cx| {
                    let req = if action == Action::Retry {
                        json!({"op":"creationRetry","job":id,"attempt":attempt})
                    } else {
                        json!({"op":"creationControl","job":id,"attempt":attempt,"action":action.wire()})
                    };
                    s.write_creation(req, false, cx);
                }));
            actions = actions.child(if matches!(action, Action::Resume | Action::Retry) {
                b.primary()
            } else {
                b.outline()
            });
        }
        if let Some(server) = &job.result
            && job.status == Status::Done
        {
            let id = server.id.clone();
            actions = actions.child(
                Button::new(SharedString::from(format!("open-created-server:{id}")))
                    .primary()
                    .label("管理这台服务器")
                    .disabled(self.writing)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let owner = s.owner.clone();
                        let id = id.clone();
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |workspace, cx| workspace.open_server(id, cx));
                        });
                    })),
            );
        }
        panel(cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::from(if job.status == Status::Done {
                            Glyph::Check
                        } else {
                            Glyph::Download
                        })
                        .size(px(16.))
                        .text_color(t.primary),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.primary)
                            .child(job.label()),
                    )
                    .child(hint(format!("{start}第 {} 次创建", job.attempt), cx)),
            )
            .child(subtitle(format!(
                "{label} · Minecraft {}",
                job.input.version
            )))
            .when(job.status != Status::Done, |d| d.child(job.phase_label()))
            .children(
                job.bytes
                    .filter(|_| job.status.live())
                    .map(|(done, total)| {
                        let amount = format!("{:.1} MiB", done as f64 / (1024. * 1024.));
                        let message = total.map_or_else(
                            || amount.clone(),
                            |max| format!("{amount} / {:.1} MiB", max as f64 / (1024. * 1024.)),
                        );
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .children(total.filter(|n| *n > 0).map(|n| {
                                div().flex_1().h(px(5.)).rounded_full().bg(t.muted).child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(t.primary)
                                        .w(relative(((done as f64 / n as f64).min(1.)) as f32)),
                                )
                            }))
                            .child(hint(message, cx))
                    }),
            )
            .child(hint(job.guidance(), cx))
            .children(
                job.error
                    .as_ref()
                    .map(|message| error("job-error", message, cx)),
            )
            .child(actions)
    }
}
