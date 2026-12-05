//! Home's local-pack confirmation. Estimation never creates a task; only the
//! explicit confirmation hands a durable recipe to the shared installer.
use super::super::{Desktop, Event};
use crate::transfers::bytes;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    DownloadRecipe, ImportModpackRequest, LocalPackDownloadRequest,
    player::{PlayerRequest, PlayerResult},
};
struct Import {
    service: Arc<AppService>,
    runtime: Handle,
    path: Entity<InputState>,
    name: Entity<InputState>,
    keep: bool,
    revision: u64,
    reserve: Option<String>,
    cost: Option<String>,
    estimating: bool,
    busy: bool,
    picking: bool,
    error: Option<String>,
    timer: Option<Task<()>>,
    _sub: Subscription,
    owner: WeakEntity<Desktop>,
    window: AnyWindowHandle,
}
impl Desktop {
    pub(crate) fn import_pack(&self, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let s = self.service.clone();
        let rt = self.runtime.clone();
        let form = cx.new(|cx| Import::new(s, rt, owner, w, cx));
        w.open_dialog(cx, move |d, _, cx| {
            let can_close = !form.read(cx).busy;
            d.centered()
                .title("导入本地整合包")
                .w(px(540.))
                .overlay_closable(can_close)
                .keyboard(can_close)
                .close_button(can_close)
                .child(form.clone())
        });
    }
}
impl Import {
    fn new(
        service: Arc<AppService>,
        runtime: Handle,
        owner: WeakEntity<Desktop>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = cx.new(|cx| {
            InputState::new(w, cx).placeholder("选择或粘贴 .mrpack、.zip 或 .json 文件路径")
        });
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("留空使用整合包自带的名称"));
        let sub = cx.subscribe(&path, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.path_changed(cx)
            }
        });
        Self {
            service,
            runtime,
            path,
            name,
            owner,
            window: w.window_handle(),
            keep: false,
            revision: 0,
            reserve: None,
            cost: None,
            estimating: false,
            busy: false,
            picking: false,
            error: None,
            timer: None,
            _sub: sub,
        }
    }
    fn path(&self, cx: &App) -> PathBuf {
        PathBuf::from(self.path.read(cx).value().trim())
    }
    fn path_changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        let rev = self.revision;
        self.keep = false;
        self.cost = None;
        self.reserve = None;
        self.estimating = false;
        self.error = None;
        self.timer = None;
        let path = self.path(cx);
        if !path.as_os_str().is_empty() {
            let rt = self.runtime.clone();
            self.timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let size = rt
                    .spawn_blocking(move || AppService::pack_reserve_estimate(&path))
                    .await;
                let label = match size {
                    Ok(Ok(s)) => match s.declared_bytes {
                        Some(n) => format!(
                            "预计额外占用 {}，实际大小按保存结果计算。",
                            bytes(s.archive_bytes.saturating_add(n))
                        ),
                        None => format!(
                            "原包 {}，另需保存的外链资源大小暂未知。",
                            bytes(s.archive_bytes)
                        ),
                    },
                    _ => "暂时无法估算额外空间。".into(),
                };
                let _ = view.update(cx, |s, cx| {
                    if rev == s.revision {
                        s.reserve = Some(label);
                        cx.notify()
                    }
                });
            }));
        }
        cx.notify()
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.picking {
            return;
        }
        self.picking = true;
        cx.notify();
        let window = self.window;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择本地整合包".into()),
        });
        cx.spawn(async move |v, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|x| x.map_err(|e| e.to_string()));
            let _ = window.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.picking = false;
                    match result {
                        Ok(Some(paths)) => {
                            if let Some(path) = paths.into_iter().next() {
                                s.path.update(cx, |p, cx| {
                                    p.set_value(path.display().to_string(), w, cx)
                                })
                            }
                        }
                        Ok(None) => {}
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify()
                })
            });
        })
        .detach()
    }
    fn estimate(&mut self, cx: &mut Context<Self>) {
        if self.estimating || self.busy {
            return;
        }
        self.estimating = true;
        self.error = None;
        let rev = self.revision;
        let svc = self.service.clone();
        let archive = self.path(cx);
        let task = self
            .runtime
            .spawn(async move { svc.player_tool(PlayerRequest::PackCost { archive }).await });
        cx.spawn(async move|v,cx|{let result=task.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.message));
            let _=v.update(cx,|s,cx|{if s.revision!=rev{return} s.estimating=false;match result {
                Ok(PlayerResult::Cost(c))=>s.cost=Some(format!("已知内容预计下载 {} · 本机已有 {} · 预计可借用 {}\n仅计算包内成员，不含游戏本体、Java 和加载器。{}",bytes(c.estimated_network_bytes),bytes(c.installed_bytes.saturating_add(c.cache_bytes)),bytes(c.estimated_donor_bytes),if c.unknown_sizes>0||!c.unresolved.is_empty(){"还有未确定的项目。"}else{""})),
                Ok(_)=>s.error=Some("未能估算此整合包，仍可尝试导入。".into()),Err(e)=>s.error=Some(format!("未能估算下载量，仍可尝试导入：{e}"))}cx.notify()});
        }).detach();
        cx.notify()
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        let path = self.path(cx);
        if self.busy || self.picking || path.as_os_str().is_empty() {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        let svc = self.service.clone();
        let pack = ImportModpackRequest {
            path,
            keep_repair_materials: Some(self.keep),
            name: (!name.is_empty()).then_some(name),
            java: None,
            update_from: None,
        };
        self.busy = true;
        self.error = None;
        let w = self.window;
        let owner = self.owner.clone();
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            svc.start_download(DownloadRecipe::ImportPack(LocalPackDownloadRequest {
                pack,
                installer_java: None,
            }))
        });
        cx.spawn(async move |v, cx| {
            match task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message))
            {
                Ok(j) => {
                    let _ = w.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |s, cx| {
                            s.observe_new_job(j.task_id, true, cx);
                            let _ = s.send.send(Event::RefreshShelf);
                        });
                    });
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify()
                    });
                }
            }
        })
        .detach()
    }
}
impl Render for Import {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.path(cx);
        let has = !path.as_os_str().is_empty();
        let pack = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mrpack") || e.eq_ignore_ascii_case("zip"));
        let mute = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child("整合包文件")
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&self.path).disabled(self.busy || self.picking)),
                    )
                    .child(
                        Button::new("pack-browse")
                            .outline()
                            .label("选择文件")
                            .disabled(self.busy || self.picking)
                            .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
                    ),
            )
            .child("版本名称（可选）")
            .child(Input::new(&self.name).disabled(self.busy))
            .when(has, |d| {
                d.when(pack, |d| {
                    if let Some(cost) = &self.cost {
                        d.child(div().text_sm().child(cost.clone()))
                    } else {
                        d.child(
                            Button::new("pack-cost")
                                .ghost()
                                .label(if self.estimating {
                                    "正在核对已知文件…"
                                } else {
                                    "估算包内下载量"
                                })
                                .disabled(self.estimating || self.busy)
                                .on_click(cx.listener(|s, _, _, cx| s.estimate(cx))),
                        )
                    }
                })
                .child(
                    Checkbox::new("keep-material")
                        .label("在本机保留原包和可核对的修复材料")
                        .checked(self.keep)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, v, _, cx| {
                            s.keep = *v;
                            cx.notify()
                        })),
                )
                .child(div().text_sm().text_color(mute).child(format!(
                    "{}以后即使原链接失效，也能补回留有副本的 Mod 和资源包。",
                    self.reserve.as_deref().unwrap_or("正在估算额外空间…")
                )))
            })
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_sm().text_color(cx.theme().danger).child(e)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("pack-cancel")
                            .ghost()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("pack-install")
                            .primary()
                            .label(if self.busy {
                                "正在导入…"
                            } else {
                                "导入并安装"
                            })
                            .disabled(!has || self.busy || self.picking)
                            .on_click(cx.listener(|s, _, _, cx| s.submit(cx))),
                    ),
            )
    }
}
