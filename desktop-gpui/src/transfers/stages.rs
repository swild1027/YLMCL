//! Display only measured work. Bytes for one archive and counts for the
//! subsequent game install deliberately have different denominators.
use super::{Kind, Snapshot, State, bytes, stage_amount, stage_label, state, state_color};
use crate::ui;
use gpui_kit::{
    assets::IconName, base::TestSupportExt as _, component::ActiveTheme,
    prelude::FluentBuilder as _, *,
};
use ylmcl_contract::{DownloadStage as Stage, DownloadStageState as Status};

fn ratio(s: &Stage) -> Option<f32> {
    match s.unit.as_deref()? {
        "steps" if s.total == Some(1) => return None,
        "steps" | "bytes" | "files" | "components" => (),
        _ => return None,
    }
    let n = s.completed?;
    let total = s.total.filter(|t| *t > 0 && *t >= n)?;
    Some((n as f64 / total as f64) as f32)
}
fn bar(part: f32, ink: Hsla, height: f32, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h(px(height))
        .rounded_full()
        .overflow_hidden()
        .bg(cx.theme().muted_foreground.opacity(0.16))
        .when(part > 0., |d| {
            d.child(
                div()
                    .h_full()
                    .rounded_full()
                    .w(relative(part.clamp(0., 1.)))
                    .bg(ink),
            )
        })
}
fn is_file(id: &str) -> bool {
    matches!(
        id,
        "client"
            | "library"
            | "native"
            | "asset_index"
            | "logging"
            | "asset_object"
            | "asset_mapping"
    )
}

fn kind_label(task: &Snapshot, s: &Stage) -> &'static str {
    if s.id == "downloading" && s.unit.as_deref() == Some("bytes") && task.task_kind() == Kind::Pack
    {
        return "下载整合包原包";
    }
    if s.id == "installing_loader" {
        if task.stages.iter().any(|s| s.id == "neoforge_installer") {
            return "运行 NeoForge 安装程序";
        }
        if task.stages.iter().any(|s| s.id == "forge_installer") {
            return "运行 Forge 安装程序";
        }
    }
    stage_label(task.task_kind(), &s.id)
}

fn current(task: &Snapshot) -> Option<&Stage> {
    let active = |s: &&Stage| s.state == Status::Active;
    // Nested source work runs before the install planner becomes active.
    task.stages
        .iter()
        .rev()
        .filter(active)
        .find(|s| {
            matches!(
                s.id.as_str(),
                "installer_inputs"
                    | "installer_client"
                    | "version_index"
                    | "version_profile"
                    | "fabric_profile"
                    | "forge_checksum"
                    | "forge_installer"
                    | "forge_profile"
                    | "neoforge_checksum"
                    | "neoforge_installer"
                    | "neoforge_profile"
            )
        })
        .or_else(|| task.stages.iter().find(|s| s.id == task.phase))
        .or_else(|| {
            task.execution.activity.as_ref().and_then(|a| {
                task.stages
                    .iter()
                    .find(|s| s.id == a.phase && s.state == Status::Active)
            })
        })
}
pub(super) fn headline(task: &Snapshot, cx: &App) -> Div {
    let ink = state_color(task.state, cx);
    let mut panel = div().flex().flex_col().min_w_0().gap_2();
    // The supply panel gives the exact remaining files. Don't imply a
    // stalled network transfer by showing the parent's 0% here.
    if matches!(
        task.state,
        State::Running | State::Paused | State::Cancelling
    ) && !super::needs_files(task.state, &task.phase)
    {
        let stage = current(task);
        let label = if matches!(
            task.phase.as_str(),
            "waiting_network" | "waiting_server" | "checking_network"
        ) {
            stage_label(task.task_kind(), &task.phase)
        } else {
            stage.map_or_else(
                || stage_label(task.task_kind(), &task.phase),
                |s| kind_label(task, s),
            )
        };
        let mut amount = stage.and_then(stage_amount);
        let mut value = stage.and_then(ratio);
        // A connection is not a zero-throughput download. Once the first
        // bytes arrive the actual byte meter replaces the connection state.
        if stage.is_some_and(|s| s.id == "installer_client" && s.completed == Some(0)) {
            amount = Some("正在查找可用文件…".into());
            value = None;
        }
        // The engine's file counter covers only the install, never the ZIP.
        if matches!(
            task.phase.as_str(),
            "staging" | "downloading" | "retrying" | "hydrating_assets"
        ) && amount.is_none()
            && let Some(p) = &task.execution.progress
            && let Some(total) = p.total.filter(|&t| t > 0 && t >= p.completed)
        {
            amount = Some(format!("{} / {total} 个文件", p.completed));
            value = Some(p.completed as f32 / total as f32);
        }
        let text = amount.unwrap_or_default();
        panel = panel
            .child(
                ui::row()
                    .id("task-current-stage")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(format!("{label} {text}").trim().to_owned())
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(ui::note(text, cx))
                    .children(value.map(|v| {
                        div()
                            .text_color(ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{:.1}%", (v * 1000.).floor() / 10.))
                    })),
            )
            .children(value.map(|v| ui::row().w_full().child(bar(v, ink, 8., cx))));
    }
    let mut facts = ui::row().gap_4().flex_wrap().child(ui::note(
        format!("网络接收  {}", bytes(task.network_bytes)),
        cx,
    ));
    if let Some(n) = task.verified_bytes {
        facts = facts.child(ui::note(format!("已校验  {}", bytes(n)), cx));
    }
    if let Some(hits) = task.cache_hits {
        facts=facts.child(ui::row()
            .child(div().id("cache-hit-count").test_support().role(Role::Label)
            .aria_label(format!("文件缓存（CAS）命中 {hits} 次")).text_sm()
            .text_color(if hits>0{cx.theme().primary}else{cx.theme().muted_foreground})
            .child(format!("文件缓存（CAS）命中  {hits} 次")))
            .child(ui::explain("cache-hit-help","文件缓存（CAS）","命中表示按文件指纹找到了校验通过的缓存。","按使用次数统计，同一任务预取后再次读取也会计入。直接沿用游戏里的文件不计入，次数不能换算成节省的流量。",cx)));
    }
    panel.child(facts)
}
fn useful(s: &Stage) -> bool {
    !matches!(
        s.id.as_str(),
        "preparing"
            | "preparing_loader"
            | "transaction_open"
            | "staging_marker"
            | "staging"
            | "hydrating_assets"
            | "aborting"
            | "aborted"
            | "failed"
            | "succeeded"
    ) && (s.id != "downloading" || s.unit.as_deref() == Some("bytes"))
        && s.total != Some(0)
}

fn draw_row(task: &Snapshot, s: &Stage, cx: &App) -> impl IntoElement + use<> {
    let live = matches!(
        task.state,
        State::Running | State::Paused | State::Cancelling
    );
    let active = s.state == Status::Active && live;
    let t = cx.theme();
    let label = kind_label(task, s);
    let (text, ink) = match s.state {
        Status::Done if is_file(&s.id) => ("就绪", t.primary),
        Status::Done if s.id.starts_with("prefetch_") => ("已缓存", t.primary),
        Status::Done => ("完成", t.primary),
        Status::Incomplete
            if s.id.starts_with("prefetch_")
                && s.total.is_none()
                && matches!(
                    task.state,
                    State::Succeeded | State::Running | State::Paused
                ) =>
        {
            ("已交接", t.muted_foreground)
        }
        Status::Active if super::needs_files(task.state, &task.phase) => {
            ("待补齐", super::waiting_ink(cx))
        }
        Status::Active if active => (state(task.state), state_color(task.state, cx)),
        Status::Waiting if live && is_file(&s.id) => ("待核对", t.muted_foreground),
        Status::Waiting => (if live { "等待" } else { "未开始" }, t.muted_foreground),
        _ => (
            "未完成",
            if task.state == State::Failed {
                t.danger
            } else {
                t.muted_foreground
            },
        ),
    };
    let amount = stage_amount(s).unwrap_or_default();
    let part = ratio(s);
    ui::row()
        .id(SharedString::from(format!("stage-meter-{}", s.id)))
        .role(Role::Status)
        .test_support()
        .aria_label(format!("{label} · {text} {amount}").trim_end().to_owned())
        .w_full()
        .min_h(px(38.))
        .rounded(px(8.))
        .px_2()
        .gap_3()
        .when(active, |d| d.bg(ink.opacity(0.075)))
        .child(
            div()
                .w(px(19.))
                .items_center()
                .justify_center()
                .flex()
                .text_color(ink)
                .when(s.state == Status::Done, |d| {
                    d.child(ui::icon(IconName::Check))
                })
                .when(s.state != Status::Done, |d| {
                    d.child(
                        div()
                            .size(px(9.))
                            .rounded_full()
                            .border_1()
                            .border_color(ink)
                            .when(active, |d| d.bg(ink)),
                    )
                }),
        )
        .child(div().w(px(185.)).text_sm().child(label))
        .child(
            ui::row()
                .flex_1()
                .when_some(part, |d, v| d.child(bar(v, ink, 5., cx))),
        )
        .child(ui::note(amount, cx))
        .child(
            div()
                .w(px(66.))
                .text_right()
                .text_sm()
                .text_color(ink)
                .child(text),
        )
}

pub(super) fn steps(task: &Snapshot, cx: &App) -> Option<Div> {
    let archive = task.stages.iter().any(|s| s.id == "gtnh_archive")
        || (task.task_kind() == Kind::Pack
            && task.source_page.as_deref()
                == Some("https://www.gtnewhorizons.com/version-history/"));
    let mut rows: Vec<_> = task.stages.iter().filter(|s| useful(s)).collect();
    if task.task_kind() == Kind::Url {
        return None;
    }
    if !archive && rows.len() < 2 && !task.task_kind().prepares_game() {
        return None;
    }
    // A long Forge step must not push concurrent transfers off the screen.
    // Keep each group in start order and put completed work below live rows.
    let multi = rows.iter().filter(|s| s.state == Status::Active).count() > 1;
    let caching = rows.iter().any(|s| s.id.starts_with("prefetch_"));
    if matches!(task.state, State::Running | State::Paused) {
        rows.sort_by_key(|s| match s.state {
            Status::Active => 0,
            Status::Waiting => 1,
            _ => 2,
        });
    }
    let mut panel =
        ui::panel(cx)
            .gap_1()
            .child(ui::row().mb_2().child(ui::section("分阶段进度")).when(
                multi && task.state == State::Running && task.phase != "awaiting_files",
                |d| d.child(ui::note("多项同时进行", cx)),
            ));
    if caching {
        panel = panel.child(
            ui::note(
                if rows
                    .iter()
                    .any(|s| s.total.is_none() && s.id.starts_with("prefetch_"))
                {
                    "预取只统计已核对的缓存。其余文件交给安装步骤处理，文件就绪时会再核对一次。"
                } else {
                    "安装期间先把能验证的文件存进缓存。后续核对游戏目录时会复用这些文件。"
                },
                cx,
            )
            .mb_1(),
        );
    }
    if archive {
        panel = panel.child(
            ui::note(
                "GTNH 以完整 ZIP 分发，先下载原包。后续游戏文件和运行库可按指纹复用。",
                cx,
            )
            .mb_2(),
        );
    }
    if task.state == State::Running
        && !super::needs_files(task.state, &task.phase)
        && let Some(a) = &task.execution.activity
        && let Some(first) = a.current_files.first()
    {
        let suffix = if a.files_in_progress > 1 {
            format!(" 等 {} 个文件", a.files_in_progress)
        } else {
            String::new()
        };
        let text = if first.role == "pack_file" && task.required_files.is_empty() {
            task.file_feedback
                .clone()
                .unwrap_or_else(|| format!("正在核对  {}{suffix}", first.name))
        } else {
            format!("正在处理  {}{suffix}", first.name)
        };
        panel = panel.child(ui::note(text, cx).truncate().mb_1());
    }
    for s in rows {
        panel = panel.child(draw_row(task, s, cx));
    }
    if archive
        && matches!(task.state, State::Running | State::Paused)
        && !task
            .stages
            .iter()
            .any(|s| s.id == "recovering" || is_file(&s.id))
    {
        for id in [
            "reading_manifest",
            "extracting_overrides",
            "finalizing_import",
            "game_install",
        ] {
            if !task.stages.iter().any(|s| s.id == id) {
                panel = panel.child(draw_row(
                    task,
                    &Stage {
                        id: id.into(),
                        state: Status::Waiting,
                        completed: None,
                        total: None,
                        unit: None,
                    },
                    cx,
                ))
            }
        }
    }
    Some(panel)
}

#[cfg(test)]
mod tests {
    use super::{Stage, Status, ratio};
    #[test]
    fn percentages_require_a_real_denominator() {
        let mut s = Stage {
            id: "gtnh_archive".into(),
            state: Status::Active,
            completed: Some(675000000),
            total: Some(754596395),
            unit: Some("bytes".into()),
        };
        assert!((ratio(&s).unwrap() - 0.8945).abs() < 0.001);
        s.total = None;
        assert_eq!(ratio(&s), None);
        s.total = Some(0);
        assert_eq!(ratio(&s), None);
        s.total = Some(1);
        assert_eq!(ratio(&s), None);
        s.completed = Some(1);
        s.unit = Some("steps".into());
        assert_eq!(ratio(&s), None);
        s.total = Some(6);
        assert_eq!(ratio(&s), Some(1. / 6.));
    }
}
