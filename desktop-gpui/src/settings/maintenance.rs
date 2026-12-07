use super::{muted, section, title};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    *,
};
use std::{path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
pub(super) struct Tools {
    svc: Arc<AppService>,
    rt: Handle,
    root: PathBuf,
    screen: Option<bool>,
    entries: Vec<(&'static str, PathBuf, bool)>,
    key: Option<Entity<InputState>>,
    busy_key: bool,
    reading: bool,
    seq: u64,
    error: Option<String>,
    notice: Option<&'static str>,
}
impl Tools {
    pub(super) fn new(svc: Arc<AppService>, rt: Handle, root: PathBuf) -> Self {
        Self {
            svc,
            rt,
            root,
            screen: None,
            entries: vec![],
            key: None,
            busy_key: false,
            reading: false,
            seq: 0,
            error: None,
            notice: None,
        }
    }
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.screen = None;
        self.key = None;
        self.error = None;
        self.notice = None;
        self.reading = false;
        cx.notify()
    }
    pub(super) fn locations(&mut self, cx: &mut Context<Self>) {
        if self.screen == Some(false) {
            return;
        }
        self.screen = Some(false);
        self.key = None;
        self.read(cx)
    }
    pub(super) fn refresh_locations(&mut self, cx: &mut Context<Self>) {
        if self.screen == Some(false) {
            self.seq += 1;
            self.reading = false;
            self.read(cx);
        }
    }
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        self.error = None;
        self.entries.clear();
        let seq = self.seq;
        let svc = self.svc.clone();
        let dir = self.root.clone();
        let t = self.rt.spawn_blocking(move || {
            let dl = svc
                .launcher_state()
                .map_err(|e| e.message)?
                .settings
                .download;
            let mut v = vec![
                ("资料目录", dir.clone()),
                (
                    "下载缓存",
                    dl.cache_dir.unwrap_or_else(|| dir.join("cache")),
                ),
                ("游戏实例", dir.join("instances")),
                ("启动日志", dir.join("logs")),
            ];
            if let Some(p) = dl.target_dir {
                v.push(("独立安装目录", p))
            }
            Ok::<_, String>(
                v.into_iter()
                    .map(|(k, p)| {
                        let exists = p.is_dir();
                        (k, p, exists)
                    })
                    .collect(),
            )
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.seq != seq {
                    return;
                }
                s.reading = false;
                match r {
                    Ok(v) => s.entries = v,
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn credentials(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.screen = Some(true);
        if self.key.is_none() {
            self.key = Some(cx.new(|cx| {
                InputState::new(w, cx)
                    .masked(true)
                    .placeholder("输入 CurseForge API Key")
            }))
        }
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy_key {
            return;
        }
        let Some(input) = &self.key else { return };
        let key = input.read(cx).value().trim().to_owned();
        if key.is_empty() {
            self.error = Some("请先输入 API Key。".into());
            cx.notify();
            return;
        }
        self.busy_key = true;
        self.notice = None;
        self.error = None;
        self.key = None;
        self.credentials(w, cx);
        let seq = self.seq;
        let svc = self.svc.clone();
        let t = self
            .rt
            .spawn(async move { svc.configure_curseforge(&key).await.map_err(|e| e.message) });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.busy_key = false;
                if s.seq == seq {
                    match r {
                        Ok(()) => s.notice = Some("密钥已加密保存，可在下载中心使用 CurseForge。"),
                        Err(e) => s.error = Some(e),
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Tools {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = section(cx);
        if self.screen == Some(true) {
            d = d
                .child(title("CurseForge"))
                .child(muted(
                    "密钥验证后加密保存在当前 Windows 用户下。在下载中心切换资源来源。",
                    cx,
                ))
                .child("CurseForge API Key");
            if let Some(e) = &self.key {
                d = d.child(
                    div().max_w(px(480.)).child(
                        Input::new(e)
                            .aria_label("CurseForge API Key")
                            .disabled(self.busy_key),
                    ),
                )
            }
            d = d.child(
                div().child(
                    Button::new("configure-cf")
                        .primary()
                        .label(if self.busy_key {
                            "正在验证…"
                        } else {
                            "验证并保存"
                        })
                        .disabled(self.busy_key)
                        .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                ),
            );
        } else {
            d = d.child(title("资料位置")).child(muted(
                "查看当前这份启动器资料的实际位置。定位目录不会改变路径或移动文件。",
                cx,
            ));
            for (k, p, exists) in &self.entries {
                let path = p.clone();
                d = d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_2()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(*k)
                                .child(muted(p.display().to_string(), cx)),
                        )
                        .child(
                            Button::new(*k)
                                .outline()
                                .accessibility_label(format!("定位{k}"))
                                .label(if *exists {
                                    "定位目录"
                                } else {
                                    "尚未创建"
                                })
                                .disabled(!exists)
                                .on_click(move |_, _, cx| cx.reveal_path(&path)),
                        ),
                );
            }
            d = d.child(
                div().child(
                    Button::new("read-locations")
                        .ghost()
                        .label(if self.reading {
                            "正在读取…"
                        } else {
                            "重新读取位置"
                        })
                        .disabled(self.reading)
                        .on_click(cx.listener(|s, _, _, cx| s.read(cx))),
                ),
            );
        }
        d.children(
            self.error
                .clone()
                .map(|e| div().text_sm().text_color(cx.theme().danger).child(e)),
        )
        .children(self.notice.map(|n| muted(n, cx)))
    }
}
