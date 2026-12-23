//! Optional signed workspaces belong to the title bar. Never start a manager
//! (or accept an unverified package) to decide which navigation tab to paint.
use crate::file_work::FileWork;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::path::PathBuf;
use ylmcl_desktop_host::suite_install;
#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Server,
    Player,
}
impl EventEmitter<Destination> for Modules {}
pub(crate) struct Modules {
    pub(crate) official: Option<Entity<crate::releases::Panel>>,
    root: PathBuf,
    files: FileWork,
    ready: bool,
    enabled: bool,
    reading: u64,
    busy: Option<&'static str>,
    opened: bool,
    sheet_epoch: u64,
    confirm: bool,
    incoming: Option<(PathBuf, suite_install::LocalReview)>,
    note: Option<Result<String, String>>,
}
impl Modules {
    pub(crate) fn new(root: PathBuf, files: FileWork, cx: &mut Context<Self>) -> Self {
        let mut s = Self {
            official: None,
            root,
            files,
            ready: false,
            enabled: false,
            reading: 0,
            busy: None,
            opened: false,
            sheet_epoch: 0,
            confirm: false,
            incoming: None,
            note: None,
        };
        s.refresh(cx);
        s
    }
    pub(crate) fn installed(&self) -> bool {
        self.enabled
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.reading += 1;
        let seq = self.reading;
        let root = self.root.clone();
        let t = self.files.run(move || suite_install::installed(&root));
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if seq != s.reading {
                    return;
                }
                s.ready = true;
                match r {
                    Ok(on) => s.enabled = on,
                    Err(e) => {
                        s.enabled = false;
                        s.note = Some(Err(e))
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(crate) fn show(view: &Entity<Self>, w: &mut Window, cx: &mut App) {
        Self::show_inner(view, true, w, cx)
    }

    pub(crate) fn dropped(view: &Entity<Self>, path: PathBuf, w: &mut Window, cx: &mut App) {
        Self::show_inner(view, false, w, cx);
        view.update(cx, |s, cx| s.review(path, cx));
    }

    fn show_inner(view: &Entity<Self>, online: bool, w: &mut Window, cx: &mut App) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let epoch = view.update(cx, |s, cx| {
            if online && let Some(panel) = &s.official {
                panel.update(cx, |p, cx| p.discover(cx));
            }
            s.opened = true;
            s.sheet_epoch = s.sheet_epoch.wrapping_add(1);
            s.incoming = None;
            s.confirm = false;
            s.note = None;
            s.refresh(cx);
            cx.notify();
            s.sheet_epoch
        });
        let v = view.clone();
        let trigger = w.focused(cx);
        w.open_sheet(cx, move |d, w, cx| {
            let c = v.clone();
            let focus = trigger.clone();
            let busy = v.read(cx).busy.is_some();
            let width = (w.viewport_size().width - px(12.)).min(px(420.));
            d.title("服主套件")
                .size(width)
                .overlay_closable(!busy)
                .resizable(false)
                .child(v.clone())
                .on_close(move |_, w, cx| {
                    if c.read(cx).sheet_epoch != epoch {
                        return;
                    }
                    c.update(cx, |s, _| {
                        s.opened = false;
                        s.incoming = None;
                        s.confirm = false
                    });
                    if let Some(f) = focus.clone() {
                        w.defer(cx, move |w, cx| f.focus(w, cx))
                    }
                })
        });
    }
    fn to(&mut self, d: Destination, w: &mut Window, cx: &mut Context<Self>) {
        self.opened = false;
        w.close_sheet(cx);
        cx.emit(d)
    }
    pub(crate) fn accepts_drop(&self) -> bool {
        self.opened && self.busy.is_none() && self.incoming.is_none() && !self.confirm
    }
    pub(crate) fn review(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy.is_some() || !self.opened || self.confirm {
            return;
        }
        self.incoming = None;
        if !suite_install::verification_configured() {
            self.note = Some(Err("无法确认签名。请使用带套件公钥的启动器。".into()));
            cx.notify();
            return;
        }
        self.busy = Some("正在核对发行清单和签名…");
        self.note = None;
        self.reading += 1;
        let root = self.root.clone();
        let epoch = self.sheet_epoch;
        let work = self.files.run(move || {
            if ylmcl_app::intake::identify(&path)? != ylmcl_app::intake::Kind::Suite {
                return Err("这里可拖入服主套件 ZIP。其他内容请先关闭套件面板。".into());
            }
            let proof = suite_install::review_local(&root, &path)?;
            Ok::<_, String>((path, proof))
        });
        cx.spawn(async move |v, cx| {
            let answer = work.await.and_then(|v| v);
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                if s.opened && s.sheet_epoch == epoch {
                    match answer {
                        Ok(item) => s.incoming = Some(item),
                        Err(e) => s.note = Some(Err(e)),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn pick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.install(None, w, cx)
    }
    fn install(
        &mut self,
        dropped: Option<(PathBuf, suite_install::LocalReview)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(if dropped.is_some() {
            "正在校验并载入套件…"
        } else {
            "请选择签名套件 ZIP。"
        });
        self.note = None;
        self.reading += 1;
        let p = dropped.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("载入签名套件 ZIP".into()),
            })
        });
        let root = self.root.clone();
        let files = self.files.clone();
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = async {
                let (file, proof) = if let Some((path, proof)) = dropped {
                    (path, Some(proof))
                } else {
                    let Some(file) = p
                        .ok_or("没有选择套件")?
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                        .and_then(|mut ps| ps.pop())
                    else {
                        return Ok(false);
                    };
                    (file, None)
                };
                let live = v
                    .update(cx, |s, cx| {
                        s.busy = Some("正在校验并载入套件…");
                        cx.notify();
                        s.opened
                    })
                    .unwrap_or(false);
                if !live {
                    return Ok(false);
                }
                files
                    .run(move || match proof {
                        Some(review) => suite_install::install_reviewed(&root, &file, &review),
                        None => suite_install::install(&root, &file),
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                Ok::<_, String>(true)
            }
            .await;
            let mut go = false;
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                match r {
                    Ok(true) => {
                        s.enabled = true;
                        s.ready = true;
                        s.note = Some(Ok("套件已载入。".into()));
                        go = s.opened
                    }
                    Ok(false) => {}
                    Err(e) => s.note = Some(Err(e)),
                }
                cx.notify()
            });
            if go {
                let _ = win.update(cx, |_, w, cx| {
                    v.update(cx, |s, cx| s.to(Destination::Server, w, cx))
                });
            }
        })
        .detach();
        cx.notify()
    }
    fn act(&mut self, off: bool, w: &Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || !self.enabled {
            return;
        }
        self.busy = Some(if off {
            "正在停用套件…"
        } else {
            "正在创建快捷方式…"
        });
        self.note = None;
        self.confirm = false;
        self.reading += 1;
        let root = self.root.clone();
        let win = w.window_handle();
        let t = self.files.run(move || {
            if off {
                suite_install::deactivate(&root)
            } else {
                #[cfg(windows)]
                {
                    suite_install::shortcut(&root).map(drop)
                }
                #[cfg(not(windows))]
                {
                    Err("桌面快捷方式仅适用于 Windows。".into())
                }
            }
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let mut leave = false;
            let _ = v.update(cx, |s, cx| {
                s.busy = None;
                s.note = Some(r.map(|()| {
                    if off {
                        s.enabled = false;
                        leave = true;
                        "已停用，服务器资料保留。".into()
                    } else {
                        "桌面快捷方式已创建。".into()
                    }
                }));
                cx.notify()
            });
            if leave {
                let _ = win.update(cx, |_, w, cx| {
                    v.update(cx, |s, cx| s.to(Destination::Player, w, cx))
                });
            }
        })
        .detach();
        cx.notify()
    }
}
impl Render for Modules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let mut actions = div().flex().flex_wrap().gap_2();
        let local = ylmcl_desktop_host::suite_install::verification_configured();
        let online = local && ylmcl_desktop_host::distribution::configured();
        if self.ready {
            actions = actions.child(
                Button::new("activate-suite")
                    .when(self.enabled, |b| b.primary())
                    .when(!self.enabled, |b| b.outline())
                    .label(if self.enabled {
                        "进入服主端"
                    } else {
                        "载入本地签名包"
                    })
                    .disabled(busy || (!self.enabled && !local))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.enabled {
                            s.to(Destination::Server, w, cx)
                        } else {
                            s.pick(w, cx)
                        }
                    })),
            );
            if self.enabled {
                actions = actions
                    .child(
                        Button::new("replace-suite")
                            .outline()
                            .label("安装其他版本")
                            .disabled(busy || !local)
                            .on_click(cx.listener(|s, _, w, cx| s.pick(w, cx))),
                    )
                    .child(
                        Button::new("deactivate-suite")
                            .outline()
                            .label("停用套件")
                            .disabled(busy || self.confirm)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.confirm = true;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("suite-shortcut")
                            .outline()
                            .label("创建桌面快捷方式")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| s.act(false, w, cx))),
                    )
            }
        } else {
            actions = actions.child("正在检查套件…")
        }
        let t = cx.theme();
        let mut body=crate::ui::column().gap_4().p(px(17.))
            .child(crate::ui::row().gap_3()
                .child(img(crate::command_core::still_icon()).size(px(62.)).rounded(px(11.)).flex_shrink_0())
                .child(crate::ui::column().flex_1().gap_1()
                    .child(crate::ui::section("服主控制台"))
                    .child(crate::ui::tag(if self.enabled{"套件已启用"}else if self.ready{"尚未启用"}else{"正在检查"},t.primary))))
            .child(crate::ui::note("新建或接入 Minecraft 服务端，管理世界、玩家、模组与备份。切回游玩时，服务端可以继续运行。",cx));
        if !local {
            body=body.child(crate::ui::message("此构建未配置套件验证公钥，无法载入本地签名包或在线安装。请使用支持服主套件的构建。",false,cx));
        } else if !online {
            body = body.child(crate::ui::note(
                if cfg!(ylmcl_closed_beta) { "将内测包「开服」文件夹里的服主套件 ZIP 拖到这里即可，套件无需解压。" } else { "将签名的服主套件 ZIP 拖到此处即可载入。" },
                cx,
            ));
        }
        if let Some((path, proof)) = &self.incoming {
            let label = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let detail = proof.replaces.as_ref().map_or_else(
                || "载入后即可进入服主端。".to_owned(),
                |old| format!("将切换当前套件 {old}，保留服务器资料。"),
            );
            body = body.child(
                crate::ui::column()
                    .gap_2()
                    .p_3()
                    .bg(t.secondary)
                    .rounded(px(12.))
                    .id("suite-drop-preview")
                    .test_support()
                    .child(crate::ui::section("发行清单签名已验证"))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("服主套件 {}", proof.version)),
                    )
                    .child(div().text_sm().truncate().child(label))
                    .child(crate::ui::note(detail, cx))
                    .child(crate::ui::note("确认后会逐项核对套件文件。", cx))
                    .child(
                        crate::ui::row()
                            .gap_2()
                            .child(
                                Button::new("suite-drop-commit")
                                    .primary()
                                    .disabled(busy)
                                    .label("确认载入")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if s.busy.is_none()
                                            && let Some(review) = s.incoming.take()
                                        {
                                            s.install(Some(review), w, cx)
                                        }
                                    })),
                            )
                            .child(
                                Button::new("suite-drop-cancel")
                                    .ghost()
                                    .disabled(busy)
                                    .label("取消")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.incoming = None;
                                        s.refresh(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        } else {
            body = body.child(actions)
        }
        if online && self.incoming.is_none() {
            body = body.children(self.official.clone());
        }
        if self.confirm {
            body = body
                .child(
                    div()
                        .text_sm()
                        .child("停用后将返回客户端。服务器资料不会被删除。"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("keep-suite")
                                .outline()
                                .label("保留套件")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.confirm = false;
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("confirm-suite-off")
                                .danger()
                                .label("确认停用")
                                .on_click(cx.listener(|s, _, w, cx| s.act(true, w, cx))),
                        ),
                )
        }
        body.id("suite-actions")
            .overflow_y_scroll()
            .test_support()
            .children(self.busy.map(|l| div().text_sm().child(l)))
            .children(self.note.as_ref().map(|n| {
                let (text, color) = match n {
                    Ok(s) => (s, cx.theme().muted_foreground),
                    Err(e) => (e, cx.theme().danger),
                };
                div().text_sm().text_color(color).child(text.clone())
            }))
    }
}
