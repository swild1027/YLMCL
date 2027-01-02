//! Give the player a next step. Keep the original, per-attempt diagnostics
//! available without turning every error into a log viewer.
use super::*;
use ylmcl_contract::{CommandError, CommandProblem, ErrorCode};

struct Explanation {
    title: &'static str,
    body: String,
}

fn explain(kind: Kind, error: &CommandError) -> Explanation {
    let message = error.message.trim();
    let issue = |title, body: &str| Explanation {
        title,
        body: body.to_owned(),
    };
    if kind == Kind::Resource
        && let Some(name) = AppService::resource_conflict_name(error)
    {
        return Explanation {
            title: "已有同名文件",
            body: format!(
                "已保留原来的 {name}。请先打开文件夹核对。要安装这份资源，请将原文件移到别处再重试。"
            ),
        };
    }
    let pack = kind.is_pack();
    match error.problem.as_deref() {
        Some(CommandProblem::DisabledResource) if kind == Kind::Resource => {
            return issue(
                "已经有一份停用的资源",
                "请先在已安装内容中核对这份资源，再决定是否启用或移除。",
            );
        }
        Some(CommandProblem::InvalidArchive) if pack => {
            return issue(
                "整合包可能不完整",
                "无法读取压缩包。请检查下载是否完成，或重新获取完整的整合包后再导入。",
            );
        }
        Some(CommandProblem::Archive) if pack => {
            return issue(
                "无法打开整合包",
                "请检查压缩包是否完整、文件是否仍在原来的位置，并确认可以读取。",
            );
        }
        Some(CommandProblem::StorageFull) => {
            return issue(
                "磁盘空间不足",
                "请检查下载位置和游戏所在磁盘的可用空间，腾出空间后再试。",
            );
        }
        Some(CommandProblem::AccessDenied) => {
            return issue(
                "无法访问文件",
                "请检查文件夹的访问权限，以及文件是否正被其他程序使用。",
            );
        }
        Some(CommandProblem::Integrity) => {
            return issue(
                "文件校验未通过",
                "收到的内容与来源提供的校验值不符。请确认文件版本和下载来源后再试。",
            );
        }
        _ => {}
    }

    // Keep concise, actionable provider messages e.g. a version restriction.
    // A detailed diagnostic must never be interpreted as a file or URL action.
    let readable = message
        .chars()
        .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
        && message.chars().take(121).count() <= 120
        && !message.contains(['\\', '/', '\n', '\r', '{', '}']);
    let fallback = match error.code {
        ErrorCode::SourceCooling => ("下载源暂时不可用", "请稍后再试，或检查下载源设置。"),
        ErrorCode::NetworkFailed => ("下载遇到网络问题", "请检查网络连接和下载来源，稍后再试。"),
        ErrorCode::LinkRequiresAction => (
            "下载链接需要确认",
            "请检查原链接是否仍然有效，以及来源是否需要手动下载。",
        ),
        ErrorCode::JavaNotFound => ("缺少合适的 Java", "请在 Java 环境中检查所需版本是否可用。"),
        ErrorCode::Committed => (
            "请先核对任务结果",
            "任务已经提交。请检查游戏库或保存位置，避免重复操作。",
        ),
        _ if pack => (
            "整合包处理未完成",
            "请核对整合包版本和所需文件。可以展开技术详情查看具体原因。",
        ),
        _ if kind == Kind::Resource => (
            "资源安装未完成",
            "请核对目标游戏与资源版本。可以展开技术详情查看具体原因。",
        ),
        _ => ("任务未完成", "请展开技术详情，核对出错的文件或下载来源。"),
    };
    issue(fallback.0, if readable { message } else { fallback.1 })
}

pub(crate) fn resource_summary(error: &CommandError) -> String {
    if let Some(name) = AppService::resource_conflict_name(error) {
        return format!("已保留同名文件 {name}。打开下载任务可核对文件位置。");
    }
    let e = explain(Kind::Resource, error);
    format!("{}。{}", e.title, e.body)
}

impl Transfers {
    fn open_conflict_folder(&mut self, cx: &mut Context<Self>) {
        let Some((id, exec)) = self.active_attempt() else {
            return;
        };
        let check = (id.to_owned(), exec.to_owned());
        let (id, exec) = check.clone();
        let svc = self.service.clone();
        let work = self
            .runtime
            .spawn_blocking(move || svc.download_conflict_folder(&id, &exec));
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |s, cx| {
                if !s.visible
                    || s.action_pending().is_some()
                    || s.active_attempt() != Some((&check.0, &check.1))
                {
                    return;
                }
                match result {
                    Ok(Ok(path)) => {
                        s.note = None;
                        cx.open_with_system(&path);
                    }
                    _ => {
                        s.note =
                            Some("无法确认原来的文件夹，请回到游戏库核对这份游戏的位置。".into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn conflict_button(&self, cx: &Context<Self>) -> Button {
        Button::new("task-conflict-folder")
            .outline()
            .icon(ui::icon(Glyph::FolderOpen))
            .label("打开文件夹")
            .disabled(self.action_pending().is_some())
            .on_click(cx.listener(|s, _, _, cx| s.open_conflict_folder(cx)))
    }

    pub(super) fn problem_panel(
        &self,
        detail: &Snapshot,
        controls: Div,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let error = detail.error.as_ref();
        let explanation = if let Some(e) = error {
            explain(detail.task_kind(), e)
        } else {
            Explanation {
                title: "任务记录未能保存",
                body: "请先核对任务结果和磁盘空间。下次打开启动器时，记录可能不完整。".into(),
            }
        };
        let expanded = self.error_details.as_ref().is_some_and(|(task, attempt)| {
            task == &detail.task_id && attempt == &detail.execution_id
        });
        let actions = controls
            .child(crate::report::quick(Some(detail)))
            .child(crate::report::button(Some(detail)))
            .child(
                Button::new("task-error-details")
                    .ghost()
                    .aria_expanded(expanded)
                    .icon(ui::icon(if expanded {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ChevronRight
                    }))
                    .label(if expanded {
                        "收起技术详情"
                    } else {
                        "查看技术详情"
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.error_details = if expanded {
                            None
                        } else {
                            s.active_attempt()
                                .map(|(id, exec)| (id.to_owned(), exec.to_owned()))
                        };
                        cx.notify();
                    })),
            );
        let mut panel = ui::column()
            .p_4()
            .gap_2()
            .w_full()
            .bg(theme.danger.opacity(0.065))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.danger.opacity(0.22))
            .child(
                ui::row()
                    .child(ui::icon(Glyph::TriangleAlert).text_color(theme.danger))
                    .child(
                        div()
                            .id("task-problem-heading")
                            .role(Role::Alert)
                            .test_support()
                            .aria_label(explanation.title)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(explanation.title),
                    ),
            )
            .child(
                div()
                    .id("task-problem-help")
                    .role(Role::Label)
                    .test_support()
                    .aria_label(explanation.body.clone())
                    .text_sm()
                    .child(explanation.body),
            )
            .when(error.is_some() && detail.persistence_error.is_some(), |p| {
                p.child(ui::note(
                    "任务记录也未能保存，请核对磁盘空间和文件夹权限。",
                    cx,
                ))
            })
            .when(!detail.execution.failed_files.is_empty(), |p| {
                p.child(ui::note(
                    format!(
                        "有 {} 个文件未完成。可在「诊断与反馈」查看每个文件的原因。",
                        detail.execution.failed_files.len() as u64
                            + detail.execution.failed_files_dropped
                    ),
                    cx,
                ))
            })
            .child(actions.mt_1())
            .child(ui::note(
                "一键反馈只发送故障分类、站点代号和失败数量，按类公开汇总，不发送日志原文。",
                cx,
            ));
        if expanded {
            let mut text = error
                .map(|e| format!("{} · {}", e.code.as_str(), e.message))
                .unwrap_or_default();
            if let Some(e) = &detail.persistence_error {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(e);
            }
            panel = panel.child(
                div()
                    .id("task-error-raw")
                    .role(Role::Label)
                    .test_support()
                    .aria_label(text.clone())
                    .mt_1()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .child(text),
            );
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{AppService, CommandError, CommandProblem, ErrorCode, Kind, explain};

    #[test]
    fn path_and_raw_error_stay_in_details_but_short_guidance_survives() {
        let remote = CommandError::new(
            ErrorCode::NetworkFailed,
            "连接失败 https://example.invalid/link",
        );
        let issue = explain(Kind::Pack, &remote);
        assert!(!issue.body.contains("example.invalid"));
        let short = CommandError::invalid_argument("请先检查所需的加载器。");
        assert_eq!(explain(Kind::Pack, &short).body, short.message);
        let archive = CommandError::invalid_argument(
            r"无法打开整合包 C:\private\source.zip：invalid Zip archive: Could not find EOCD",
        );
        let issue = explain(Kind::PackImport, &archive);
        assert!(!issue.body.contains("private"));
        assert!(issue.title.contains("整合包"));
    }

    #[test]
    fn a_generic_failure_cannot_offer_a_folder_action() {
        let e = CommandError::new(ErrorCode::InstallFailed, "file already exists");
        assert!(AppService::resource_conflict_name(&e).is_none());
        let e = CommandError::invalid_argument(
            "file already exists and is not managed by this receipt or has changed; move it before installing this file",
        );
        assert!(AppService::resource_conflict_name(&e).is_none());
        let e = CommandError::new(ErrorCode::InstallFailed, "checksum mismatch");
        assert_ne!(explain(Kind::Url, &e).title, "文件校验未通过");
        let e = CommandError::new(ErrorCode::InstallFailed, "opaque")
            .with_problem(CommandProblem::Integrity);
        assert_eq!(explain(Kind::Url, &e).title, "文件校验未通过");
    }
}
