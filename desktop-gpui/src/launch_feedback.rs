//! Only the final receipt for this session may drive an unexpected-exit prompt.
//! Keep clipboard content out of the durable UI and never fall back to "latest".
use crate::{Desktop, Event, launch_java::Finish, ui};
use gpui_kit::{
    assets::IconName,
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::collections::VecDeque;
use ylmcl_contract::{CommandError, CommandProblem, ErrorCode, SessionReport, SessionState};

#[derive(Default)]
pub(super) struct Feedback {
    pending: VecDeque<Problem>,
    presenting: bool,
}

pub(super) struct Problem {
    instance: String,
    session: Option<String>,
    pub(super) summary: String,
    title: &'static str,
    detail: String,
    cause: Option<CommandProblem>,
}

impl Problem {
    pub(super) fn startup(instance: String, message: String) -> Self {
        Self::reported(
            instance,
            CommandError::new(ErrorCode::InstallFailed, message),
        )
    }

    pub(super) fn reported(instance: String, error: CommandError) -> Self {
        let detail = filtered(&error.message);
        let mut problem = Self {
            instance,
            session: None,
            cause: match error.code {
                ErrorCode::NeedsReauth => Some(CommandProblem::LoginRequired),
                _ => error.problem.map(|p| *p),
            },
            title: "游戏未能启动",
            detail,
            summary: String::new(),
        };
        problem.summary = problem.explanation();
        problem
    }
    fn exit(report: SessionReport, early: bool) -> Self {
        let title = if report.state == SessionState::Lost {
            "无法确认游戏状态"
        } else if early {
            "游戏未能启动"
        } else {
            "游戏异常退出"
        };
        let detail = match report.exit_code {
            Some(code) => format!("退出码 {code}"),
            None if report.state == SessionState::Terminated => "进程已被终止".into(),
            None => "未能取得退出码".into(),
        };
        Self {
            instance: report.instance_id.unwrap_or_default(),
            session: Some(report.session_id),
            cause: None,
            title,
            summary: format!("{title} · {detail}"),
            detail,
        }
    }
    fn explanation(&self) -> String {
        if self.session.is_some() {
            return match self.title {
                "游戏未能启动" => "还没检测到游戏窗口，游戏进程就退出了。",
                "无法确认游戏状态" => "启动器与游戏失去了联系。请先确认游戏是否仍在运行。",
                _ => "游戏没有正常关闭。再次启动前，可以先复制这次运行的信息，方便排查原因。",
            }
            .into();
        }
        let msg = self.detail.as_str();
        match self.cause.as_ref() {
            Some(CommandProblem::MissingGameFiles) => {
                return "游戏缺少必要文件。可在「版本资料与修复」中选择「补全游戏文件」，确认后再下载。".into();
            }
            Some(CommandProblem::PreLaunch) => {
                return "启动前命令没有成功执行。请检查这份游戏的启动设置。".into();
            }
            Some(CommandProblem::LoginRequired) => {
                return "请在账号菜单中重新登录，或为这份游戏选择可用的账号。".into();
            }
            Some(CommandProblem::InvalidLaunchPlan) => {
                return "无法读取这份游戏的启动配置。请检查版本文件与依赖是否完整。".into();
            }
            Some(CommandProblem::GameBusy) => {
                return "这份游戏可能仍在运行。请先检查已经打开的游戏窗口。".into();
            }
            Some(CommandProblem::JavaStart) => {
                return "系统未能启动 Java。请检查所选 Java 是否存在且可以运行。".into();
            }
            _ => {}
        }
        if msg.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
            let mut text: String = msg.chars().take(116).collect();
            if text.len() < msg.len() {
                text.push('…');
            }
            text
        } else {
            "准备游戏时遇到了问题。可以复制本次启动信息，或在「运行与诊断」中查看详情。".into()
        }
    }
}

pub(super) fn settled(
    result: Result<SessionReport, tokio::sync::oneshot::error::RecvError>,
    early: bool,
) -> Result<Finish, String> {
    let report = result.map_err(|_| "游戏进程监督已中断，暂时无法确认退出状态。".to_string())?;
    if report.state == SessionState::Exited && report.exit_code == Some(0) {
        return Ok(Finish::Ended(
            if early {
                "游戏已退出，未检测到游戏窗口。"
            } else {
                "游戏已正常退出。"
            }
            .into(),
        ));
    }
    Ok(Finish::Problem(Box::new(Problem::exit(report, early))))
}

// Remove whole credential-bearing lines. Redacting only the first word after
// Authorization, for example, leaves the actual bearer value in the clipboard.
pub(super) fn filtered(input: &str) -> String {
    let mut out = String::new();
    let mut masked = false;
    for raw in input.lines() {
        let lower = raw.to_ascii_lowercase();
        if [
            "accesstoken",
            "access_token",
            "refreshtoken",
            "refresh_token",
            "--token",
            "token=",
            "token:",
            "token\"",
            "authorization",
            "bearer ",
            "--auth_session",
            "--password",
            "password=",
            "password\"",
            "password ",
            "passwd",
            "secret=",
            "xboxlive=",
            "api_key",
            "apikey",
            "password:",
            "x-api-key",
            "client_secret",
            "set-cookie",
            "cookie:",
            "--username",
            "--uuid",
            "--xuid",
            "userproperties",
            "launching with arguments",
            "session id is",
            "--clientid",
            "--userproperties",
            "--proxypass",
            "--proxyuser",
            "private key",
            "--session ",
            "-dhttp.proxy",
            "-dhttps.proxy",
        ]
        .iter()
        .any(|k| lower.contains(k))
        {
            if !masked {
                out.push_str("[已隐藏敏感参数]\n");
            }
            masked = true;
            continue;
        }
        masked = false;
        out.push_str(raw);
        out.push('\n');
        if out.len() >= 65536 {
            break;
        }
    }
    out.trim_end().to_owned()
}

impl Desktop {
    pub(super) fn refresh_launch_controls(&self, cx: &mut Context<Self>) {
        if let Some(panel) = &self.manager {
            panel.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn read_exit_notices(&self, expected: Option<String>) {
        let data = self.data.clone();
        let app = self.service.clone();
        let send = self.send.clone();
        self.runtime.spawn_blocking(move || {
            for notice in ylmcl_session::ExitNotice::pending(&data, expected.as_deref()) {
                let Ok(reports) = app.list_instance_sessions(&notice.instance) else {
                    continue;
                };
                let Some(report) = reports.sessions.into_iter().find(|r| {
                    r.session_id == notice.session
                        && r.instance_id.as_deref() == Some(&notice.instance)
                        && r.state == SessionState::Exited
                        && r.ended_unix_ms.is_some()
                        && r.exit_code.is_some_and(|code| code != 0)
                }) else {
                    continue;
                };
                let _ = send.send(Event::LaunchProblem(Box::new(Problem::exit(report, false))));
            }
        });
    }

    pub(super) fn queue_problem(&mut self, problem: Problem) {
        self.launch_feedback.pending.push_back(problem);
    }

    // Render is also reached when the GPUI window has just been re-created.
    // Defer opening until the dialog host is mounted on that exact window.
    pub(super) fn present_failure(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.launch_feedback.pending.is_empty() || self.launch_feedback.presenting {
            return;
        }
        self.launch_feedback.presenting = true;
        let owner = cx.weak_entity();
        let window = w.window_handle();
        cx.defer(move |cx| {
            let opened = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |d, cx| {
                    let Some(problem) = d.launch_feedback.pending.pop_front() else {
                        d.launch_feedback.presenting = false;
                        return;
                    };
                    let game = d
                        .shelf
                        .as_ref()
                        .and_then(|s| s.rows.iter().find(|r| r.instance.id == problem.instance))
                        .map(|r| r.display_name());
                    let title = problem.title;
                    let header = format!(
                        "YLMCL · {title}\n{}\n{}",
                        game.as_deref().unwrap_or("Minecraft"),
                        problem.detail
                    );
                    let (copy, state) = if problem.session.is_some() {
                        (None, "正在读取本次运行日志…")
                    } else {
                        (Some(filtered(&header)), "仅复制这次启动的错误信息。")
                    };
                    let desktop = cx.weak_entity();
                    let view = cx.new(|_| Prompt {
                        desktop,
                        game,
                        problem,
                        copy,
                        state,
                        has_log: false,
                        copied: false,
                    });
                    if let Some(session) = view.read(cx).problem.session.clone() {
                        let instance = view.read(cx).problem.instance.clone();
                        let app = d.service.clone();
                        let task = d
                            .files
                            .run(move || app.failed_session_log(&instance, &session));
                        view.update(cx, |_, cx| {
                            cx.spawn(async move |prompt, cx| {
                                let log = task
                                    .await
                                    .ok()
                                    .and_then(Result::ok)
                                    .filter(|s| !s.trim().is_empty());
                                let _ = prompt.update(cx, |p, cx| {
                                    let text = if let Some(log) = log {
                                        p.has_log = true;
                                        p.state =
                                            "复制日志末尾，已过滤常见凭据。分享前请检查隐私。";
                                        format!("{header}\n\n{log}")
                                    } else {
                                        p.state = "本次日志不可用，仍可复制退出信息。";
                                        header
                                    };
                                    p.copy = Some(filtered(&text));
                                    cx.notify();
                                });
                            })
                            .detach();
                        });
                    }
                    let owner = cx.weak_entity();
                    // GPUI closes custom buttons directly. Observe the dialog
                    // body's lifetime for button, Escape and title-bar closes.
                    view.update(cx, |_, cx| {
                        cx.on_release(move |_, cx| {
                            cx.defer(move |cx| {
                                let _ = owner.update(cx, |d, cx| {
                                    d.launch_feedback.presenting = false;
                                    cx.notify();
                                });
                            });
                        })
                        .detach();
                    });
                    w.open_dialog(cx, move |dlg, _, _| {
                        dlg.centered()
                            .entrance(DialogEntrance::FadeSlide)
                            .w(px(492.))
                            .title(title)
                            .child(view.clone())
                    });
                });
            });
            if opened.is_err() {
                let _ = owner.update(cx, |d, cx| {
                    d.launch_feedback.presenting = false;
                    cx.notify();
                });
            }
        });
    }

    pub(super) fn launch_status(
        &self,
        id: &str,
        hero: bool,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        if !self.game_launch.active() || self.game_launch.game().map(String::as_str) != Some(id) {
            return None;
        }
        let text = self.game_launch.message().trim_end_matches('…').to_owned();
        let t = cx.theme();
        use ylmcl_contract::LaunchStage::*;
        let (glyph, label) = match self.game_launch.stage() {
            Some(CheckingIdentity) => (IconName::UserRound, "核对账号"),
            Some(ResolvingVersion) => (IconName::Box, "检查游戏版本"),
            Some(SelectingJava) => (IconName::Monitor, "选择 Java"),
            Some(DownloadingJava) => (IconName::Download, "下载 Java"),
            Some(PreparingFiles) => (IconName::Package, "准备游戏文件"),
            Some(RunningPreLaunchCommand) => (IconName::Terminal, "执行启动前命令"),
            Some(StartingProcess) => (IconName::Play, "启动游戏进程"),
            Some(WaitingForWindow) => (IconName::Gamepad, "等待游戏窗口"),
            Some(WindowSlow) => (IconName::Gamepad, "游戏仍在加载"),
            Some(WindowReady) => (IconName::Check, "游戏已打开"),
            _ => (IconName::Play, "准备启动"),
        };
        let fg = if hero {
            t.primary_foreground
        } else {
            t.primary
        };
        Some(
            div()
                .id("launch-near-action")
                .test_support()
                .role(Role::Status)
                .aria_label(text)
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .rounded(px(if hero { 13. } else { 9. }))
                .h(px(if hero { 57. } else { 36. }))
                .min_w(px(if hero { 226. } else { 132. }))
                .px_3()
                .flex_shrink_0()
                .bg(if hero {
                    t.primary
                } else {
                    t.primary.opacity(0.12)
                })
                .text_color(fg)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if hero { 18. } else { 14. }))
                .child(
                    if matches!(
                        self.game_launch.stage(),
                        Some(WaitingForWindow | WindowSlow)
                    ) {
                        hourglass(fg, if hero { 22. } else { 16. }).into_any_element()
                    } else {
                        ui::icon(glyph)
                            .text_color(fg)
                            .size(px(if hero { 21. } else { 16. }))
                            .into_any_element()
                    },
                )
                .child(label)
                .when(
                    self.game_launch.waiting_secs() > 0
                        && matches!(
                            self.game_launch.stage(),
                            Some(WaitingForWindow | WindowSlow)
                        ),
                    |d| {
                        let seconds = self.game_launch.waiting_secs();
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(fg.opacity(0.80))
                                .child(format!("{}:{:02}", seconds / 60, seconds % 60)),
                        )
                    },
                ),
        )
    }
}

// Same stepped edges as the play mark. The elapsed time supplies the
// heartbeat; the icon does not request frames.
fn hourglass(ink: Hsla, side: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * x / 12.,
                    bounds.origin.y + bounds.size.height * y / 12.,
                )
            };
            for (x, y, r, b) in [
                (1., 0., 11., 1.),
                (2., 1., 3., 4.),
                (9., 1., 10., 4.),
                (3., 4., 4., 5.),
                (8., 4., 9., 5.),
                (4., 5., 8., 7.),
                (3., 7., 4., 8.),
                (8., 7., 9., 8.),
                (2., 8., 3., 11.),
                (9., 8., 10., 11.),
                (1., 11., 11., 12.),
                (4., 3., 8., 4.),
                (5., 4., 7., 5.),
                (5., 8., 7., 9.),
                (4., 9., 8., 10.),
            ] {
                window.paint_quad(fill(Bounds::from_corners(at(x, y), at(r, b)), ink));
            }
        },
    )
    .size(px(side))
}

struct Prompt {
    desktop: WeakEntity<Desktop>,
    game: Option<String>,
    problem: Problem,
    copy: Option<String>,
    state: &'static str,
    has_log: bool,
    copied: bool,
}
impl Render for Prompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let target = &self.problem.instance;
        let can_open = self.problem.cause == Some(CommandProblem::MissingGameFiles)
            && self.desktop.upgrade().is_some_and(|owner| {
                let d = owner.read(cx);
                d.shelf
                    .as_ref()
                    .is_some_and(|s| s.rows.iter().any(|r| &r.instance.id == target))
                    && !(d.page == crate::Page::Manage
                        && d.manager
                            .as_ref()
                            .is_some_and(|m| m.read(cx).instance_id() == target))
            });
        let log = self.problem.session.is_some() && (self.has_log || self.copy.is_none());
        ui::column()
            .w_full()
            .gap_4()
            .child(
                ui::row()
                    .gap_3()
                    .child(
                        div()
                            .size(px(42.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(12.))
                            .bg(t.danger.opacity(0.12))
                            .text_color(t.danger)
                            .child(ui::icon(IconName::TriangleAlert).size(px(22.))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.game.clone().unwrap_or_else(|| "Minecraft".into())),
                    )
                    .when(self.problem.session.is_some(), |r| {
                        r.child(ui::tag(self.problem.detail.clone(), t.muted_foreground))
                    }),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .line_height(px(23.))
                    .child(self.problem.explanation()),
            )
            .child(ui::note(self.state, cx))
            .child(
                ui::row()
                    .flex_wrap()
                    .justify_end()
                    .when(can_open, |row| {
                        row.child(
                            Button::new("inspect-launch-game")
                                .outline()
                                .icon(ui::icon(IconName::Box))
                                .label("查看这份游戏")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let id = s.problem.instance.clone();
                                    let Some(owner) = s.desktop.upgrade() else {
                                        return;
                                    };
                                    let page = owner.read(cx).page;
                                    w.close_dialog(cx);
                                    // Re-resolve by stable id in the current shelf. A removed
                                    // game can never fall back to the selected or first row.
                                    crate::navigation::after_event(
                                        s.desktop.clone(),
                                        w.window_handle(),
                                        page,
                                        cx,
                                        move |desktop, w, cx| desktop.inspect_missing_files(&id, w, cx),
                                    );
                                })),
                        )
                        .child(div().flex_1())
                    })
                    .child(
                        Button::new("dismiss-launch-problem")
                            .outline()
                            .label("关闭")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("copy-launch-problem")
                            .primary()
                            .icon(ui::icon(if self.copied {
                                IconName::Check
                            } else {
                                IconName::FileText
                            }))
                            .disabled(self.copy.is_none())
                            .label(if self.copied {
                                "已复制"
                            } else if log {
                                "复制本次日志"
                            } else if self.problem.session.is_some() {
                                "复制退出信息"
                            } else {
                                "复制启动信息"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(text) = &s.copy {
                                    #[cfg(feature = "ui-replay")]
                                    if cx.has_global::<TestClipboard>() {
                                        cx.global_mut::<TestClipboard>().0 = Some(text.clone());
                                    } else {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.clone(),
                                        ));
                                    }
                                    #[cfg(not(feature = "ui-replay"))]
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                    s.copied = true;
                                    cx.notify();
                                }
                            })),
                    ),
            )
    }
}

#[cfg(feature = "ui-replay")]
#[derive(Default)]
pub(crate) struct TestClipboard(pub(crate) Option<String>);
#[cfg(feature = "ui-replay")]
impl Global for TestClipboard {}

#[cfg(test)]
mod tests {
    use super::{Problem, filtered};
    #[test]
    fn export_hides_credential_lines_and_keeps_the_cause() {
        let input = "--accessToken bad1
Authorization: Bearer bad2
password=bad3
{\"refresh_token\":\"bad4\"}
java.lang.IllegalArgumentException: unexpected token on line 4
\tat mod.Main";
        let copied = filtered(input);
        assert!(!copied.contains("bad"));
        assert!(copied.contains("unexpected token") && copied.contains("mod.Main"));
    }
    #[test]
    fn keep_technical_paths_out_of_the_home_summary() {
        let p = Problem::reported(
            "id".into(),
            super::CommandError::new(
                super::ErrorCode::InstallFailed,
                "opaque C:/Users/test/x.jar",
            )
            .with_problem(super::CommandProblem::MissingGameFiles),
        );
        assert_eq!(
            Problem::startup("id".into(), "client jar is missing: x".into()).cause,
            None
        );
        assert!(
            p.summary.contains("缺少")
                && !p.summary.contains("Users")
                && p.detail.contains("x.jar")
        );
    }
}
