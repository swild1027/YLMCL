//! Prepare the reviewed game using its current components. Installer inputs
//! live for this operation only. They do not modify the game's launch Java.
use super::*;
use gpui_kit::component::{
    Disableable,
    input::{Input, InputState},
};

pub(super) struct Files {
    target: Target,
    advanced: crate::disclosure::Disclosure,
    java: Entity<InputState>,
    hash: Entity<InputState>,
    working: bool,
    problem: Option<String>,
}

impl Files {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            target,
            advanced: Default::default(),
            java: cx.new(|cx| InputState::new(w, cx).placeholder("自动选择安装器所需的 Java")),
            hash: cx.new(|cx| InputState::new(w, cx).placeholder("默认使用来源提供的校验值")),
            working: false,
            problem: None,
        }
    }
    pub(super) fn working(&self) -> bool {
        self.working
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let java = self.java.read(cx).value();
        let hash = self.hash.read(cx).value();
        let java = (!java.trim().is_empty()).then(|| PathBuf::from(java.trim()));
        let hash = (!hash.trim().is_empty()).then(|| hash.trim().to_owned());
        let t = self.target.clone();
        self.working = true;
        self.problem = None;
        let work = t.files.run(move || {
            t.app
                .start_reviewed_game_install(&t.instance, java, hash)
                .map(|result| result.job_id)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |panel, cx| {
            match work.await.and_then(|answer| answer) {
                Err(e) => {
                    let _ = panel.update(cx, |p, cx| {
                        p.working = false;
                        p.problem = Some(e);
                        cx.notify()
                    });
                }
                Ok(job) => {
                    let _ = t.window.update(cx, |_, w, cx| {
                        // No synchronous parent navigation from a panel update.
                        let target = panel
                            .read_with(cx, |p, _| p.target.instance.id.clone())
                            .ok();
                        let _ = t.desktop.update(cx, |d, cx| {
                            let current = d.page == crate::Page::Manage
                                && d.manager.as_ref().is_some_and(|m| {
                                    Some(m.read(cx).instance_id()) == target.as_deref()
                                });
                            if current {
                                w.close_dialog(cx)
                            }
                            d.observe_new_job(job, current, cx);
                            cx.notify()
                        });
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
}

impl Render for Files {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let here = &self.target.instance;
        let installer = here
            .components
            .iter()
            .any(|c| matches!(c.id.as_str(), "forge" | "neoforge"));
        let busy = self.working;
        let mut body=crate::ui::column().gap_3()
          .child(crate::ui::section(crate::player::subtitle(here)))
          .child(quiet("按当前版本检查游戏本体、依赖库和资源，重新获取缺失或校验不符的文件。完成后可在下载任务里查看结果。",cx));
        if installer {
            body = body
                .child(quiet(
                    "安装器会在本机运行。只使用可信来源，游戏启动时的 Java 保持不变。",
                    cx,
                ))
                .child(
                    self.advanced
                        .button("game-file-options", "安装器选项", w, cx)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.advanced.toggle(cx.reduce_motion());
                            cx.notify()
                        })),
                );
            if self.advanced.open() {
                body = body
                    .child("安装器 Java（可选）")
                    .child(
                        crate::ui::row()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.java)
                                        .aria_label("安装器 Java 路径")
                                        .disabled(busy),
                                ),
                            )
                            .child(
                                Button::new("browse-game-installer-java")
                                    .outline()
                                    .label("浏览…")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        crate::catalog::plan::choose_path(s.java.clone(), w, cx)
                                    })),
                            ),
                    )
                    .child("安装器 SHA-1（可选）")
                    .child(
                        Input::new(&self.hash)
                            .aria_label("安装器 SHA-1")
                            .disabled(busy),
                    )
                    .child(quiet(
                        "仅在来源无法提供校验值时，填写你已核对过的 40 位 SHA-1。",
                        cx,
                    ));
            } else if !self.java.read(cx).value().trim().is_empty()
                || !self.hash.read(cx).value().trim().is_empty()
            {
                body = body.child(quiet("本次将使用手填的安装器选项。", cx))
            }
        }
        if let Some(problem) = &self.problem {
            body = body.child(message("review-files-error", problem.clone(), true, cx));
        }
        surface(
            w,
            body,
            actions(cx)
                .child(
                    Button::new("cancel-game-repair")
                        .ghost()
                        .label("取消")
                        .disabled(busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("confirm-game-repair")
                        .primary()
                        .label(if busy {
                            "正在提交…"
                        } else if here.installed {
                            "检查并补全"
                        } else {
                            "开始安装"
                        })
                        .disabled(busy)
                        .on_click(cx.listener(|p, _, _, cx| p.submit(cx))),
                ),
        )
    }
}
