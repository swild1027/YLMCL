//! Pairing attaches to the registered game, never to an inferred script.
//! Only a reviewed Python environment can be opened from this dialog.
use super::*;
use crate::ui as view;
use gpui_kit::component::{
    ActiveTheme, Disableable, WindowExt,
    button::{Button, ButtonVariants},
};

const LOAD: &str = "!!MCDR plugin load ylmcl_bridge.py";

// Keep the distinguishing final component even when the three reviewed
// paths share a long prefix. Hover always shows the full original.
fn brief(path: &str) -> String {
    fn width(ch: char) -> usize {
        if ch.is_ascii() { 1 } else { 2 }
    }
    if path.chars().map(width).sum::<usize>() <= 46 {
        return path.to_owned();
    }
    let prefix = path
        .split_once('\\')
        .filter(|(drive, _)| drive.len() == 2 && drive.ends_with(':'))
        .map(|(drive, _)| drive)
        .unwrap_or_default();
    let mut budget = 39usize;
    let mut start = path.len();
    for (i, ch) in path.char_indices().rev() {
        if width(ch) > budget {
            break;
        }
        budget -= width(ch);
        start = i;
    }
    let suffix = &path[start..];
    let tail = suffix
        .split_once('\\')
        .map(|(_, v)| v)
        .filter(|s| s.len() > suffix.len() / 2)
        .unwrap_or(suffix);
    format!(r"{prefix}\…\{tail}")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    paired: bool,
    root: String,
    outer: Option<String>,
    plugin: Option<String>,
    proof: Option<String>,
    pairing: Option<String>,
    python: Option<PathBuf>,
    conflict: Option<String>,
    live: Option<Status>,
    #[serde(default)]
    missing_script: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Pair,
    Launch,
    Start,
    Unpair,
    Exit,
}
impl Action {
    fn operation(self) -> &'static str {
        match self {
            Self::Pair => "mcdrPair",
            Self::Launch => "mcdrLaunch",
            Self::Start => "mcdrStart",
            Self::Unpair => "mcdrUnpair",
            Self::Exit => "mcdrExit",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Pair => "安装插件并配对",
            Self::Launch => "确认打开 MCDR",
            Self::Start => "确认开服",
            Self::Unpair => "确认解除配对",
            Self::Exit => "关闭 MCDR",
        }
    }
}

struct Panel {
    owner: WeakEntity<Workspace>,
    window: AnyWindowHandle,
    rt: Handle,
    data: PathBuf,
    id: String,
    name: String,
    review: Option<Review>,
    error: Option<String>,
    reading: bool,
    writing: bool,
    revoke: bool,
    copied: bool,
}

impl Workspace {
    pub(in crate::server) fn open_mcdr(
        &self,
        expected: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self
            .selected_row()
            .filter(|row| row.id == expected && row.provider.is_none())
        else {
            return;
        };
        if self.writing || !self.active {
            return;
        }
        let owner = cx.weak_entity();
        let panel = cx.new(|cx| {
            let mut p = Panel {
                owner,
                window: w.window_handle(),
                rt: self.runtime.clone(),
                data: self.data.clone(),
                id: row.id.clone(),
                name: row.caption(),
                review: None,
                error: None,
                reading: false,
                writing: false,
                revoke: false,
                copied: false,
            };
            p.refresh(None, cx);
            p
        });
        w.open_dialog(cx, move |dialog, _, cx| {
            let idle = !panel.read(cx).writing;
            dialog
                .centered()
                .w(px(560.))
                .title("MCDR 连接")
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(panel.clone())
        });
    }
}

impl Panel {
    fn refresh(&mut self, python: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.reading || self.writing {
            return;
        }
        self.reading = true;
        self.revoke = false;
        self.error = None;
        let data = self.data.clone();
        let msg = json!({"op":"mcdrReview","id":self.id,"python":python});
        let task = self
            .rt
            .spawn_blocking(move || decode::<Review>(request(&data, msg)?, "mcdrReview"));
        cx.spawn(async move |panel, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = panel.update(cx, |s, cx| {
                s.reading = false;
                s.review = None;
                match result {
                    Ok(r) => {
                        if let Some(live) = &r.live {
                            let _ = s.owner.update(cx, |owner, cx| {
                                if owner.selected.as_ref() == Some(&s.id)
                                    && owner.status.as_ref() != Some(live)
                                    && owner.active
                                    && !owner.writing
                                {
                                    owner.read(false, cx);
                                }
                            });
                        }
                        s.review = Some(r)
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn pick(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.writing {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择已安装 MCDReforged 的 python.exe".into()),
        });
        self.reading = true;
        cx.spawn(async move |panel, cx| {
            let result = prompt
                .await
                .map_err(|_| "文件选择器已关闭".to_string())
                .and_then(|v| v.map_err(|e| e.to_string()));
            let _ = panel.update(cx, |s, cx| {
                s.reading = false;
                match result {
                    Ok(Some(mut paths)) => s.refresh(paths.pop(), cx),
                    Err(e) => s.error = Some(e),
                    Ok(None) => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn submit(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(r) = self.review.as_ref() else {
            return;
        };
        if self.reading || self.writing || (action == Action::Unpair && !self.revoke) {
            return;
        }
        let id = self.id.clone();
        if !matches!(
            self.owner.update(cx, |s, cx| {
                s.active && s.selected.as_ref() == Some(&id) && s.begin_write(cx)
            }),
            Ok(true)
        ) {
            self.error = Some("所选服务器已改变。请关闭后重新核对。".into());
            cx.notify();
            return;
        }
        self.writing = true;
        let data = self.data.clone();
        let msg = json!({"op":action.operation(),"id":id,"confirmed":true,
            "requestId":uuid::Uuid::new_v4().simple().to_string(),
            "proof":r.proof,"pairing":r.pairing,"python":r.python,
            "generation":r.live.as_ref().and_then(|s|s.generation.as_ref())});
        let task = self.rt.spawn_blocking(move || request(&data, msg));
        let owner = self.owner.clone();
        let window = self.window;
        cx.spawn(async move |panel, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|v| v);
            let message = match action {
                // The overview immediately refreshes its live state. Never
                // leave an obsolete "waiting" notice above a running game.
                Action::Pair | Action::Launch | Action::Start | Action::Exit => "",
                Action::Unpair if result.as_ref().is_ok_and(|v| v["removed"] != true) => {
                    "已解除配对。原插件缺失或已经变化，未删除文件。"
                }
                Action::Unpair => "已解除配对并移除连接插件。外部进程不受影响。",
            };
            let _ = owner.update(cx, |s, cx| {
                if s.selected.as_ref() == Some(&id) {
                    s.finish(
                        result.as_ref().map(|_| ()).map_err(Clone::clone),
                        message,
                        true,
                        cx,
                    );
                } else {
                    s.writing = false;
                    cx.notify()
                }
            });
            if result.is_ok() && action != Action::Pair {
                if panel.upgrade().is_some() {
                    let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
                }
            } else {
                let _ = panel.update(cx, |s, cx| {
                    s.writing = false;
                    if let Err(e) = result {
                        s.review = None;
                        s.error = Some(e);
                        cx.notify();
                    } else {
                        s.refresh(None, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify()
    }
    fn location(
        &self,
        label: &'static str,
        path: &str,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let display = display_path(path).to_owned();
        view::row()
            .w_full()
            .child(view::note(label, cx).w(px(82.)).flex_shrink_0())
            .child(
                div()
                    .id(label)
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .child(brief(&display))
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(display.clone()).build(w, cx)
                    }),
            )
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.reading || self.writing;
        let mut body = view::column().w_full().gap_3();
        let mut footer = view::row().w_full().gap_2();
        let mut action = None;
        if let Some(r) = &self.review {
            let live = r.live.as_ref();
            let link = live.and_then(|s| s.mcdr.as_ref());
            let connected = link.is_some_and(|m| m.connected);
            let owned = link.is_some_and(|m| m.owned);
            let label = if !r.paired {
                "尚未配对"
            } else if connected {
                "已连接"
            } else {
                "等待连接"
            };
            let mut summary = view::panel(cx)
                .p_3()
                .gap_2()
                .child(
                    view::row()
                        .justify_between()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.name.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .flex_shrink_0()
                                .text_color(if connected {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                })
                                .child(label),
                        ),
                )
                .child(self.location("游戏目录", &r.root, cx));
            if let Some(path) = &r.outer {
                summary = summary.child(self.location("MCDR", path, cx));
            }
            if !r.paired
                && let Some(path) = &r.plugin
            {
                summary = summary.child(self.location("连接插件", path, cx));
            }
            body = body.child(summary);
            if self.revoke {
                body=body.child(view::section("解除与这份 MCDR 的配对？"))
                    .child(view::note("移除由 YLMCL 安装且没有改动的连接插件。保留服务器、世界、MCDR 配置和其他插件。外部进程将继续运行。",cx));
                action = Some(Action::Unpair);
            } else {
                if let Some(e) = &r.conflict {
                    body = body.child(view::message(e.clone(), true, cx));
                } else if !r.paired {
                    body=body.child(view::section("保留原来的插件和权限"))
                        .child(view::note("确认后向外层 plugins 目录添加本机连接插件。配对后，这个 Windows 账号可通过此套件查看控制台、发送指令和停服。",cx))
                        .child(view::note("配对不会开服。只连接你信任的 MCDR 环境。",cx));
                    action = Some(Action::Pair);
                } else if !connected {
                    if let Some(e) = link.and_then(|m| m.message.as_ref()) {
                        body = body.child(view::message(e.clone(), true, cx));
                    }
                    if let Some(p) = &r.python {
                        body=body.child(view::section("打开独立的 MCDR 控制台"))
                            .child(self.location("Python",&p.to_string_lossy(),cx))
                            .child(view::note("请确认没有其他 MCDR 在使用此目录。将加载此环境的程序和插件，连接后再决定是否开服。",cx));
                        action = Some(Action::Launch);
                    } else {
                        body = body
                            .child(view::section("连接已打开的 MCDR"))
                            .child(view::note(
                                "若已开服，在原控制台执行下方指令，再点「检查连接」。无需重启游戏。",
                                cx,
                            ))
                            .child(
                                view::row()
                                    .child(div().flex_1().text_sm().child(LOAD))
                                    .child(
                                        Button::new("mcdr-copy")
                                            .outline()
                                            .label(if self.copied {
                                                "已复制"
                                            } else {
                                                "复制指令"
                                            })
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    LOAD.into(),
                                                ));
                                                s.copied = true;
                                                cx.notify();
                                            })),
                                    ),
                            );
                    }
                    if !owned {
                        body = body.child(
                            view::row()
                                .w_full()
                                .justify_between()
                                .child(view::note(
                                    if r.python.is_some() {
                                        "换用其他环境"
                                    } else {
                                        "若还没打开，可从本机 Python 环境启动"
                                    },
                                    cx,
                                ))
                                .child(
                                    Button::new("mcdr-python")
                                        .outline()
                                        .label("选择 Python…")
                                        .tooltip(
                                            "选择已安装 MCDReforged 的 Python 环境中的 python.exe",
                                        )
                                        .disabled(busy)
                                        .on_click(cx.listener(|s, _, _, cx| s.pick(cx))),
                                ),
                        );
                    }
                } else {
                    let stopped = live.is_some_and(Status::stopped);
                    body=body.child(view::section(if stopped {"游戏已停服"}else{"游戏由 MCDR 管理"}))
                        .child(view::note(if stopped{"MCDR 将执行当前配置的启动命令。请确认程序、插件和模组来源可信。"}
                            else{"可在 YLMCL 终端查看游戏输出、发送指令。使用概览中的「保存并停服」正常结束游戏。"},cx));
                    if stopped && !r.missing_script {
                        action = Some(Action::Start);
                    }
                    if stopped && owned {
                        footer = footer.child(
                            Button::new("mcdr-exit")
                                .outline()
                                .label("关闭 MCDR")
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| s.submit(Action::Exit, cx))),
                        );
                    }
                }
                if r.missing_script {
                    body = body.child(view::message(
                        "游戏目录缺少启动脚本。请补齐内层运行文件，外层同名脚本不能替代。",
                        true,
                        cx,
                    ));
                }
                if r.paired && !owned {
                    footer = footer.child(
                        Button::new("mcdr-unpair")
                            .ghost()
                            .label("解除配对…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.revoke = true;
                                cx.notify()
                            })),
                    );
                }
            }
        }
        if let Some(e) = &self.error {
            body = body.child(view::message(e.clone(), true, cx));
        }
        if self.reading {
            body = body.child(view::note("正在核对本机目录和连接…", cx));
        }
        footer = footer.child(div().flex_1());
        if !self.revoke
            && (self.error.is_some()
                || self
                    .review
                    .as_ref()
                    .is_some_and(|r| r.paired || r.conflict.is_some()))
        {
            footer = footer.child(
                Button::new("mcdr-refresh")
                    .outline()
                    .label("检查连接")
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.refresh(None, cx))),
            );
        }
        footer = footer.child(
            Button::new("mcdr-close")
                .ghost()
                .label(if self.revoke { "返回" } else { "关闭" })
                .disabled(self.writing)
                .on_click(cx.listener(|s, _, w, cx| {
                    if s.revoke {
                        s.revoke = false;
                        cx.notify()
                    } else {
                        w.close_dialog(cx);
                    }
                })),
        );
        if let Some(a) = action {
            footer = footer.child(
                Button::new(a.operation())
                    .primary()
                    .disabled(busy)
                    .label(if self.writing {
                        "正在处理…"
                    } else {
                        a.label()
                    })
                    .on_click(cx.listener(move |s, _, _, cx| s.submit(a, cx))),
            );
        }
        body.child(footer.pt_2())
    }
}
