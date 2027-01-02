//! Official YLMCL updates are independent of the optional notice feed.
use crate::{file_work::FileWork, modules::Modules};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    *,
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use ylmcl_app::AppService;
use ylmcl_desktop_host::distribution::{self, Offer, Target};

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Preferences {
    automatic: bool,
    background: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            background: false,
        }
    }
}

pub struct Panel {
    root: PathBuf,
    service: Arc<AppService>,
    files: FileWork,
    target: Target,
    modules: WeakEntity<Modules>,
    prefs: Preferences,
    offer: Option<Offer>,
    busy: bool,
    downloaded: bool,
    technical: bool,
    message: String,
    startup_note: Option<String>,
    win: AnyWindowHandle,
}
impl Panel {
    pub fn new(
        root: PathBuf,
        service: Arc<AppService>,
        files: FileWork,
        modules: WeakEntity<Modules>,
        win: AnyWindowHandle,
        target: Target,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            root,
            service,
            files,
            target,
            modules,
            win,
            prefs: Preferences::default(),
            offer: None,
            busy: false,
            downloaded: false,
            technical: false,
            message: String::new(),
            startup_note: None,
        };
        if target == Target::Launcher && distribution::configured() {
            panel.busy = true;
            let file = panel.settings();
            let data = panel.root.clone();
            let job = panel.files.run(move || {
                let prefs = match std::fs::read(file) {
                    Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
                    Err(e) => return Err(e.to_string()),
                };
                Ok((prefs, distribution::status(&data)))
            });
            cx.spawn(async move |view, cx| {
                let prefs = job.await.and_then(|r| r);
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    match prefs {
                        Ok((p, msg)) => {
                            s.prefs = p;
                            s.startup_note = msg
                        }
                        Err(e) => {
                            s.prefs.automatic = false;
                            s.message = e
                        }
                    }
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_secs(5)).await;
                while view
                    .update(cx, |s, cx| {
                        if s.prefs.automatic && distribution::configured() {
                            s.check(true, cx)
                        }
                    })
                    .is_ok()
                {
                    cx.background_executor()
                        .timer(Duration::from_secs(4 * 3600))
                        .await;
                }
            })
            .detach();
        }
        panel
    }
    fn settings(&self) -> PathBuf {
        self.root.join("native-desktop/release-settings.json")
    }
    fn save(&mut self, p: Preferences, cx: &mut Context<Self>) {
        let path = self.settings();
        self.busy = true;
        let task = self.files.run(move || {
            ylmcl_storage::write_json_atomic_blocking(path, &p).map_err(|e| e.to_string())
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(()) => s.prefs = p,
                    Err(e) => s.message = e,
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub fn discover(&mut self, cx: &mut Context<Self>) {
        if self.offer.is_none() && distribution::configured() {
            self.check(false, cx)
        }
    }
    fn check(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = "正在核对官方发行清单…".into();
        let (service, root, target) = (self.service.clone(), self.root.clone(), self.target);
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let r = files
                .run_async(async move {
                    distribution::check(&service, &root, env!("CARGO_PKG_VERSION"), target).await
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Err(e) => {
                        crate::report::update_error(&e);
                        s.message = e
                    }
                    Ok(offer) => {
                        let available = offer.available();
                        s.downloaded = false;
                        s.offer = Some(offer);
                        s.message.clear();
                        if automatic && available {
                            let win = s.win;
                            cx.defer(move |cx| {
                                let _ = win.update(cx, |_, w, cx| {
                                    w.push_notification(
                                        "YLMCL 有新版本，请前往设置 → 通知与维护查看。",
                                        cx,
                                    )
                                });
                            });
                            if s.prefs.background {
                                s.transfer(false, cx)
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    fn transfer(&mut self, confirm: bool, cx: &mut Context<Self>) {
        let Some(offer) = self.offer.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = if confirm {
            "正在核对文件与安装条件…"
        } else {
            "正在后台下载并校验…"
        }
        .into();
        let (root, service) = (self.root.clone(), self.service.clone());
        let suite_only = !offer.launcher();
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let result = if confirm {
                files
                    .run(move || distribution::confirm(&service, &root, &offer))
                    .await
            } else {
                files
                    .run_async(async move {
                        distribution::download(&service, &root, &offer)
                            .await
                            .map(|()| "已校验下载文件，等待确认安装。".to_string())
                    })
                    .await
            }
            .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(msg) => {
                        if confirm {
                            s.startup_note = None;
                        }
                        s.message = msg;
                        s.downloaded = !confirm;
                        if confirm {
                            s.offer = None;
                            if suite_only {
                                let _ = s.modules.update(cx, |m, cx| m.refresh(cx));
                            }
                        }
                    }
                    Err(e) => {
                        s.message = e;
                        if confirm {
                            s.downloaded = false;
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.target == Target::Launcher;
        let mut body = div().flex().flex_col().gap_2();
        if launcher {
            let version = include_str!("../../scripts/release/product-version.txt").trim();
            let title = format!("YLMCL {version}");
            body = body.child(
                crate::ui::row()
                    .flex_wrap()
                    .child(
                        div()
                            .id("launcher-product-version")
                            .test_support()
                            .role(Role::Label)
                            .aria_label(title.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        Button::new("release-tech")
                            .outline()
                            .label("技术信息")
                            .icon(crate::ui::icon(if self.technical {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            }))
                            .aria_expanded(self.technical)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.technical = !s.technical;
                                cx.notify();
                            })),
                    ),
            );
            if self.technical {
                let details = format!(
                    "内部兼容版本 {} · 用于核对启动器和服主套件的兼容性。",
                    env!("CARGO_PKG_VERSION")
                );
                body = body.child(
                    div()
                        .id("release-compat")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(details.clone())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(details),
                );
            }
        } else {
            body = body.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("官方服主套件"),
            );
        }
        body = body
            .child(
                crate::ui::row()
                    .flex_wrap()
                    .child(crate::report::quick(None))
                    .child(crate::report::button(None)),
            )
            .child(crate::ui::note(
                "一键反馈只发送最近的故障分类和站点代号，按类公开汇总，不发送日志原文。",
                cx,
            ));
        if let Some(note) = &self.startup_note {
            body = body.child(div().text_sm().child(note.clone()));
        }
        if !distribution::configured() {
            let note = if cfg!(ylmcl_closed_beta) {
                "封闭内测 · 手动更新。退出启动器后换用新版 YLMCL.exe，游戏资料会保留。"
            } else {
                "这个版本不使用在线更新。"
            };
            return body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(note),
            );
        }
        if launcher {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        Checkbox::new("official-auto")
                            .label("自动检查新版")
                            .checked(self.prefs.automatic)
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, on, _, cx| {
                                s.save(
                                    Preferences {
                                        automatic: *on,
                                        ..s.prefs
                                    },
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Checkbox::new("official-background")
                            .label("后台下载，安装前询问")
                            .checked(self.prefs.background)
                            .disabled(self.busy || !self.prefs.automatic)
                            .on_click(cx.listener(|s, on, _, cx| {
                                s.save(
                                    Preferences {
                                        background: *on,
                                        ..s.prefs
                                    },
                                    cx,
                                )
                            })),
                    ),
            );
        }
        if let Some(offer) = &self.offer {
            body = body.child(div().text_sm().child(offer.description()))
        }
        let mut actions = div().flex().flex_wrap().gap_2().child(
            Button::new("official-check")
                .outline()
                .label(if launcher {
                    "检查启动器更新"
                } else {
                    "检查官方套件"
                })
                .disabled(self.busy || !distribution::configured())
                .on_click(cx.listener(|s, _, _, cx| s.check(false, cx))),
        );
        if let Some(o) = self.offer.as_ref().filter(|o| o.available()) {
            let label = if self.downloaded {
                if o.launcher() {
                    "确认下次启动时安装"
                } else {
                    "确认安装套件"
                }
            } else if o.suite() && o.launcher() {
                "下载配套版本"
            } else if o.suite() {
                "下载套件"
            } else {
                "下载更新"
            };
            actions = actions.child(
                Button::new("official-action")
                    .primary()
                    .label(label)
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.transfer(s.downloaded, cx))),
            );
        }
        body.child(actions).child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(self.message.clone()),
        )
    }
}
