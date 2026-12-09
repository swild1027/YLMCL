//! The suite owns this advisory. Player launch only consumes a one-shot policy.
use crate::LaunchWindow;
use gpui_kit::{component::{button::{Button, ButtonVariants as _}, WindowExt as _}, *};
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tokio::sync::oneshot;

pub(crate) struct Choice {
    server: String,
    policy: LaunchWindow,
    answer: oneshot::Sender<Option<LaunchWindow>>,
}

impl Choice {
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn replay() -> (Self, oneshot::Receiver<Option<LaunchWindow>>) {
        let (answer, received) = oneshot::channel();
        (Self { server: "生存服 · 回放样本".into(), policy: LaunchWindow::RestoreAfterGame, answer }, received)
    }

    pub(crate) fn show(self, w: &mut Window, cx: &mut App) {
        let policy = self.policy;
        let answer = Rc::new(RefCell::new(Some(self.answer)));
        let heading = format!("「{}」正在运行", self.server);
        let detail = match policy {
            LaunchWindow::ExitWhenReady => "按原设置启动会关闭管理界面，且不会自动恢复。服务器仍将运行。",
            LaunchWindow::RestoreAfterGame => "按原设置启动会关闭管理界面，游戏结束后再恢复。服务器仍将运行。",
            LaunchWindow::KeepOpen => return,
        };
        w.open_dialog(cx, move |dialog, _, cx| {
            let canceled = answer.clone();
            let use_setting = answer.clone();
            let keep_open = answer.clone();
            dialog.centered()
                .w(px(510.))
                .title("服主套件正在管理服务器")
                .child(
                    div().flex().flex_col().gap_3()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(heading.clone()))
                        .child(crate::view::subdued(detail, cx))
                        .child(crate::view::subdued("仅影响本次启动，不修改你的启动器设置。", cx))
                        .child(div().flex().justify_end().gap_2()
                            .child(Button::new("cancel-managed-game-launch").ghost().label("取消")
                                .on_click(|_, w, cx| w.close_dialog(cx)))
                            .child(Button::new("use-configured-launch-policy").outline().label("按原设置启动")
                                .on_click(move |_, w, cx| {
                                    if let Some(reply) = use_setting.borrow_mut().take() { let _ = reply.send(Some(policy)); }
                                    w.close_dialog(cx);
                                }))
                            .child(Button::new("keep-ui-for-managed-server").primary().label("保留启动器并启动")
                                .on_click(move |_, w, cx| {
                                    if let Some(reply) = keep_open.borrow_mut().take() { let _ = reply.send(Some(LaunchWindow::KeepOpen)); }
                                    w.close_dialog(cx);
                                }))),
                )
                .on_close(move |_, _, _| {
                    if let Some(reply) = canceled.borrow_mut().take() { let _ = reply.send(None); }
                })
        });
    }
}

pub(crate) async fn resolve(
    data: PathBuf,
    setting: LaunchWindow,
    ask: impl FnOnce(Choice),
) -> Option<LaunchWindow> {
    if setting == LaunchWindow::KeepOpen { return Some(setting); }
    #[cfg(windows)]
    let server = tokio::task::spawn_blocking(move || running_server(&data))
        .await.ok().and_then(|found| match found {
            Ok(server) => server,
            Err(error) => {
                ylmcl_storage::diagnostic!("未取得服主套件的运行状态：{error}");
                None
            }
        });
    #[cfg(not(windows))]
    let server: Option<String> = { let _ = data; None };
    let Some(server) = server else { return Some(setting); };
    let (answer, received) = oneshot::channel();
    ask(Choice { server, policy: setting, answer });
    received.await.unwrap_or(None)
}

#[cfg(windows)]
fn running_server(data: &std::path::Path) -> Result<Option<String>, String> {
    use serde_json::json;
    use std::time::{Duration, Instant};
    use ylmcl_desktop_host::suite::request_existing;
    let deadline = Instant::now() + Duration::from_millis(900);
    let Some(rows) = request_existing(data, json!({"op":"list"}), deadline)? else { return Ok(None); };
    let rows: Vec<super::ServerRow> = super::decode(rows, "list")?;
    for row in rows.into_iter().filter(|row| row.provider.is_none()) {
        if Instant::now() >= deadline { break; }
        let Some(status) = request_existing(data, json!({"op":"status","id":row.id}), deadline)? else { break; };
        if is_running(&status) { return Ok(Some(row.name)); }
    }
    Ok(None)
}

#[cfg(windows)]
fn is_running(status: &serde_json::Value) -> bool {
    status["state"] == "running" && status["generation"].as_str().is_some_and(|id| !id.is_empty())
}

#[cfg(all(test, windows))]
mod tests {
    use super::{is_running, resolve};
    use crate::LaunchWindow;
    use serde_json::json;
    #[test]
    fn requires_positive_signed_manager_evidence_of_a_live_server() {
        assert!(is_running(&json!({"state":"running","generation":"live"})));
        assert!(!is_running(&json!({"state":"running"})));
        assert!(!is_running(&json!({"state":"stopped","generation":"old"})));
    }

    #[tokio::test]
    async fn keep_open_and_absent_suite_are_silent() {
        let profile = tempfile::tempdir().unwrap();
        for policy in [LaunchWindow::KeepOpen, LaunchWindow::ExitWhenReady, LaunchWindow::RestoreAfterGame] {
            let result = resolve(profile.path().to_path_buf(), policy, |_| panic!("unexpected prompt")).await;
            assert_eq!(result, Some(policy));
        }
        assert!(profile.path().read_dir().unwrap().next().is_none());
    }
}
