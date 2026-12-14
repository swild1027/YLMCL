//! The selected instance is fixed for the life of this panel. Requests use
//! the shared trial engine; the original instance is never launched here.
use crate::file_work::FileWork;
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{collections::BTreeMap, sync::Arc};
use ylmcl_app::AppService;
use ylmcl_contract::player::{
    ModTrialPlan, PlayerRequest as Request, PlayerResult as Reply, TrialChange, TrialRun, TrialSpec,
};

#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;

// None is the unchanged baseline; Some refers to this plan's group index.
#[derive(Default)]
struct Runs {
    environment: Option<String>,
    entries: BTreeMap<Option<usize>, TrialRun>,
}

impl Runs {
    fn insert(
        &mut self,
        group: Option<usize>,
        environment: String,
        run: TrialRun,
    ) -> Result<(), String> {
        let environment = if run.session_id.is_some() {
            let digest = run
                .runtime_digest
                .as_deref()
                .ok_or("缺少这次试跑的实际启动条件，不能合并比较。请开始新一轮。")?;
            format!("{environment}/{digest}")
        } else {
            self.entries.insert(group, run);
            return Ok(());
        };
        // The plan token covers grouping inputs. The finished template also
        // includes runtime files that need not be hashed just to plan a group.
        if self
            .environment
            .as_ref()
            .is_some_and(|previous| previous != &environment)
        {
            return Err(
                "试跑环境已变化，不能把这些结果放在同一轮比较。请开始新一轮，重新试跑基线和分组。"
                    .into(),
            );
        }
        self.environment = Some(environment);
        self.entries.insert(group, run);
        Ok(())
    }
}
const OBSERVE_MS: u64 = 15_000;

// The token describes the grouping inputs. The prefix identifies a set of
// frozen templates. Old panels used group-{token} without a round suffix.
fn template_key(prefix: &str, group: Option<usize>) -> String {
    format!(
        "{prefix}-{}",
        group.map_or_else(|| "baseline".into(), |i| i.to_string())
    )
}

struct Round {
    prefix: String,
    candidates: Vec<String>,
    planned: ModTrialPlan,
    runs: Runs,
    expanded: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Planning,
    Reading,
    Running,
}

pub(super) struct Panel {
    instance: String,
    service: Arc<AppService>,
    files: FileWork,
    round: Option<Round>,
    work: Option<Work>,
    error: Option<String>,
}

impl Panel {
    pub(super) fn new(instance: String, service: Arc<AppService>, files: FileWork) -> Self {
        Self {
            instance,
            service,
            files,
            round: None,
            work: None,
            error: None,
        }
    }

    fn start<T: Send + 'static>(
        &mut self,
        work: Work,
        job: impl Future<Output = Result<T, String>> + Send + 'static,
        apply: impl FnOnce(&mut Self, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.work.is_some() {
            return;
        }
        self.work = Some(work);
        self.error = None;
        let files = self.files.clone();
        cx.spawn(async move |panel, cx| {
            let result = files.run_async(job).await.and_then(|r| r);
            let _ = panel.update(cx, |s, cx| {
                s.work = None;
                match result {
                    Ok(value) => apply(s, value),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        // Once requested, preparation/observation must finish and leave its
        // receipt even if the user changes the diagnostic instance or page.
        .detach();
        cx.notify();
    }

    fn plan(&mut self, candidates: Vec<String>, restart: bool, cx: &mut Context<Self>) {
        let instance = self.instance.clone();
        let service = self.service.clone();
        self.start(
            Work::Planning,
            async move {
                let Reply::ModTrialPlan(planned) = request(
                    &service,
                    Request::PlanModTrials {
                        instance_id: instance.clone(),
                        candidates: candidates.clone(),
                    },
                )
                .await?
                else {
                    return Err("没有收到 Mod 分组结果。".into());
                };
                let (prefix, history) = if restart {
                    (
                        format!("group-{}-{}", planned.token, uuid::Uuid::new_v4().simple()),
                        Ok(Runs::default()),
                    )
                } else {
                    let trials = templates(&service, instance, &planned.token, &candidates).await?;
                    // ListTrials is ordered by creation time, not by last retry.
                    let prefix = trials
                        .last()
                        .map(|(key, _, _)| key.clone())
                        .unwrap_or_else(|| format!("group-{}", planned.token));
                    let history = read_runs(&service, trials, &prefix).await;
                    (prefix, history)
                };
                Ok((candidates, planned, prefix, history))
            },
            |s, (candidates, planned, prefix, history)| {
                let runs = match history {
                    Ok(runs) => runs,
                    Err(e) => {
                        s.error = Some(e);
                        Runs::default()
                    }
                };
                s.round = Some(Round {
                    prefix,
                    candidates,
                    planned,
                    runs,
                    expanded: None,
                });
            },
            cx,
        );
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.round else { return };
        let prefix = r.prefix.clone();
        let (token, candidates) = (r.planned.token.clone(), r.candidates.clone());
        let instance = self.instance.clone();
        let service = self.service.clone();
        self.start(
            Work::Reading,
            async move {
                let trials = templates(&service, instance, &token, &candidates).await?;
                read_runs(&service, trials, &prefix).await
            },
            |s, runs| {
                if let Some(r) = &mut s.round {
                    r.runs = runs;
                }
            },
            cx,
        );
    }

    fn run(&mut self, group: Option<usize>, cx: &mut Context<Self>) {
        let Some(round) = &self.round else { return };
        if !round.planned.plan.unresolved.is_empty()
            || group.is_some_and(|i| {
                round
                    .planned
                    .plan
                    .groups
                    .get(i)
                    .is_none_or(|g| g.disabled.is_empty())
            })
        {
            return;
        }
        let service = self.service.clone();
        let spec = TrialSpec {
            request_id: template_key(&round.prefix, group),
            instance_id: self.instance.clone(),
            environment_id: None,
            extra_inputs: Vec::new(),
            world: None,
            change: Some(TrialChange::ModGroup {
                token: round.planned.token.clone(),
                candidates: round.candidates.clone(),
                group,
            }),
        };
        self.start(
            Work::Running,
            async move {
                let Reply::Trial(trial) = request(&service, Request::CreateTrial { spec }).await?
                else {
                    return Err("没有收到副本准备结果。".into());
                };
                let Reply::Run(run) = request(
                    &service,
                    Request::RunTrial {
                        trial_id: trial.id,
                        timeout_ms: OBSERVE_MS,
                    },
                )
                .await?
                else {
                    return Err("没有收到运行观察记录。".into());
                };
                if run.inputs_digest != trial.prepared_digest {
                    return Err("运行副本与模板不同，请重新准备分组。".into());
                }
                Ok((trial.environment_digest, run))
            },
            move |s, (environment, run)| {
                if let Some(r) = &mut s.round
                    && let Err(error) = r.runs.insert(group, environment, run)
                {
                    s.error = Some(error);
                }
            },
            cx,
        );
    }
}

async fn request(service: &AppService, request: Request) -> Result<Reply, String> {
    service.player_tool(request).await.map_err(|e| e.message)
}

type Template = (String, Option<usize>, ylmcl_contract::player::TrialInfo);
async fn templates(
    service: &AppService,
    instance_id: String,
    token: &str,
    candidates: &[String],
) -> Result<Vec<Template>, String> {
    let Reply::Trials(trials) = request(service, Request::ListTrials { instance_id }).await? else {
        return Err("没有收到副本列表。".into());
    };
    let legacy = format!("group-{token}");
    let mut matched = vec![];
    for trial in trials {
        let spec = &trial.spec;
        if spec.world.is_some() || spec.environment_id.is_some() || !spec.extra_inputs.is_empty() {
            continue;
        }
        let Some(TrialChange::ModGroup {
            token: key,
            candidates: seeds,
            group,
        }) = &spec.change
        else {
            continue;
        };
        if key != token || seeds != candidates {
            continue;
        }
        let Some((prefix, _)) = spec.request_id.rsplit_once('-') else {
            continue;
        };
        if spec.request_id != template_key(prefix, *group) {
            continue;
        }
        if prefix == legacy
            || prefix
                .strip_prefix(&legacy)
                .and_then(|s| s.strip_prefix('-'))
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            matched.push((prefix.to_owned(), *group, trial));
        }
    }
    Ok(matched)
}

async fn read_runs(
    service: &AppService,
    trials: Vec<Template>,
    prefix: &str,
) -> Result<Runs, String> {
    let mut result = Runs::default();
    for (key, group, trial) in trials {
        if key == prefix {
            let Reply::Runs(mut runs) =
                request(service, Request::TrialRuns { trial_id: trial.id }).await?
            else {
                return Err("没有收到副本运行记录。".into());
            };
            if let Some(run) = runs.pop() {
                if run.inputs_digest != trial.prepared_digest {
                    return Err("运行副本与模板不同，请重新准备分组。".into());
                }
                result.insert(group, trial.environment_digest, run)?;
            }
        }
    }
    Ok(result)
}

fn outcome(run: &TrialRun) -> String {
    if let Some(code) = run.exit_code {
        return format!("真实退出码：{code}");
    }
    match run.observation.as_str() {
        "starting" => "尚未收到启动结果".into(),
        "process_started" => "已观察到启动，暂无退出回执；不代表通过".into(),
        "launch_failed" => match &run.error_code {
            Some(code) => format!("副本启动准备失败（{code}），请检查 Java 和启动前命令"),
            None => "副本启动准备失败".into(),
        },
        "ended_without_exit_code" => "进程已结束，未取得退出码".into(),
        _ => "未能确认运行结果".into(),
    }
}

fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn observation(run: Option<&TrialRun>, id: ElementId, cx: &App) -> impl IntoElement {
    let text = run.map_or_else(|| "本轮尚无运行记录".into(), outcome);
    caption(text.clone(), cx)
        .id(id)
        .aria_label(text)
        .test_support()
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.work.is_some();
        let mut body = div().flex().flex_col().gap_3().pb_3()
            .child(caption(
                "复制已识别的整合包内容，不带原世界或未识别目录。先用全部 Mod 复现，再运行保留必需前置的分组。两组单独正常但原组合失败，只能提示可能有交互冲突。",
                cx,
            ))
            .child(caption(
                "每次最多观察 15 秒，不会因此自动关闭游戏。请先正常退出副本，再试下一组；改动原实例的 Mod 后请重新计算分组。",
                cx,
            ))
            .child(div().flex().flex_wrap().gap_2()
                .child(Button::new("trial-plan").outline().label("计算建议分组")
                    .disabled(busy).on_click(cx.listener(|s, _, _, cx| s.plan(vec![], false,cx))))
                .when(self.round.is_some(), |row| row
                    .child(Button::new("trial-restart").outline().label("开始新一轮")
                        .disabled(busy).on_click(cx.listener(|s,_,_,cx|{
                            if let Some(r)=&s.round {s.plan(r.candidates.clone(),true,cx);}
                        })))
                    .child(
                    Button::new("trial-refresh").ghost().label("刷新本轮运行记录")
                        .disabled(busy).on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                )));
        if let Some(work) = self.work {
            body = body.child(caption(
                match work {
                    Work::Planning => "正在检查 Mod 和必需前置…",
                    Work::Reading => "正在核对副本的运行回执…",
                    Work::Running => "正在准备副本并观察运行；不会关闭游戏。",
                },
                cx,
            ));
        }
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .id("trial-error")
                    .test_support()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        let Some(r) = &self.round else { return body };
        body = body.child(caption(
            "同轮重试复用已准备的副本模板。开始新一轮会保留旧记录，按当前环境重新准备模板。",
            cx,
        ));
        let border = cx.theme().border;
        if !r.planned.plan.unresolved.is_empty() {
            return body.child(
                div()
                    .id("trial-unresolved")
                    .test_support()
                    .border_l_2()
                    .border_color(border)
                    .pl_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("前置关系无法确认，不会运行自动分组。")
                    .children(
                        r.planned
                            .plan
                            .unresolved
                            .iter()
                            .map(|note| caption(note.clone(), cx)),
                    ),
            );
        }
        if !r.candidates.is_empty() {
            body = body.child(
                caption(
                    format!(
                        "本轮只细分 {} 个候选；基线仍保留全部 Mod。",
                        r.candidates.len()
                    ),
                    cx,
                )
                .id("trial-refined")
                .test_support(),
            );
        } else if r.planned.plan.groups.is_empty() {
            body = body.child(caption(
                "未发现可分组的已启用 Mod；仍可使用全部 Mod 作为基线。",
                cx,
            ));
        }
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    Button::new("trial-run-baseline")
                        .primary()
                        .label("运行全部 Mod 基线")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.run(None, cx))),
                )
                .child(observation(
                    r.runs.entries.get(&None),
                    "trial-baseline-result".into(),
                    cx,
                )),
        );
        for (i, group) in r.planned.plan.groups.iter().enumerate() {
            let expanded = r.expanded == Some(i);
            body = body.child(
                div()
                    .border_t_1()
                    .border_color(border)
                    .pt_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new(("trial-group", i))
                                    .ghost()
                                    .label(format!(
                                        "第 {} 组：保留 {}，停用 {}",
                                        i + 1,
                                        group.active.len(),
                                        group.disabled.len()
                                    ))
                                    .aria_expanded(expanded)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if let Some(r) = &mut s.round {
                                            r.expanded =
                                                if r.expanded == Some(i) { None } else { Some(i) };
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(observation(
                                r.runs.entries.get(&Some(i)),
                                ("trial-group-result", i).into(),
                                cx,
                            )),
                    )
                    .when(expanded, |d| {
                        d.child(
                            div()
                                .px_2()
                                .py_2()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(caption(format!("保留：{}", group.active.join("、")), cx))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            Button::new(("trial-run-group", i))
                                                .outline()
                                                .label("运行本组副本")
                                                .disabled(busy || group.disabled.is_empty())
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.run(Some(i), cx)
                                                })),
                                        )
                                        .child(
                                            Button::new(("trial-refine-group", i))
                                                .ghost()
                                                .label("这组复现了，继续细分")
                                                .disabled(
                                                    busy || group.seeds.len() < 2
                                                        || group.seeds.len() == r.candidates.len(),
                                                )
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    if let Some(g) = s
                                                        .round
                                                        .as_ref()
                                                        .and_then(|r| r.planned.plan.groups.get(i))
                                                    {
                                                        s.plan(g.seeds.clone(), false, cx);
                                                    }
                                                })),
                                        ),
                                ),
                        )
                    }),
            );
        }
        body
    }
}
