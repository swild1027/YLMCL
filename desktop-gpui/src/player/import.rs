//! Home's local-pack confirmation. Estimation never creates a task; only the
//! explicit confirmation hands a durable recipe to the shared installer.
use super::super::{Desktop, Event};
use crate::transfers::bytes;
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::path::Path;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    DownloadRecipe, ImportModpackRequest, LocalPackDownloadRequest,
    player::{PlayerRequest, PlayerResult},
};
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

fn dropped_pack(paths: &ExternalPaths) -> Result<&str, &'static str> {
    let [path] = paths.paths() else {
        return Err("一次只能拖入一个整合包文件。");
    };
    pack_path(path)
}

pub(crate) fn pack_path(path: &Path) -> Result<&str, &'static str> {
    if !path.is_absolute() || !ordinary_path(path) {
        return Err("请选择普通文件的完整路径。");
    }
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ["mrpack", "zip", "json"]
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
    {
        return Err("请选择 .mrpack、整合包 .zip 或分发清单 .json。");
    }
    path.to_str().ok_or("该路径无法显示，请重命名后再试。")
}

#[cfg(windows)]
fn ordinary_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(
            p.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
        ),
    )
}
#[cfg(not(windows))]
fn ordinary_path(_: &Path) -> bool {
    true
}

struct Import {
    service: Arc<AppService>,
    runtime: Handle,
    path: Entity<InputState>,
    name: Entity<InputState>,
    keep: bool,
    revision: u64,
    manual: Option<String>,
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
        self.open_import(String::new(), w, cx);
    }

    pub(crate) fn open_import(&self, initial_path: String, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let s = self.service.clone();
        let rt = self.runtime.clone();
        let form = cx.new(|cx| {
            let mut import = Import::new(s, rt, owner, initial_path, w, cx);
            if !import.path(cx).as_os_str().is_empty() {
                import.path_changed(cx);
            }
            import
        });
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

    pub(crate) fn pack_drop_target(
        &self,
        root: Div,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let accepts_drop = !w.has_active_dialog(cx) && !w.has_active_sheet(cx);
        let hint = if cx.has_active_drag() && accepts_drop {
            self.pack_drop_hint
        } else {
            None
        };
        root.relative()
            .when(accepts_drop, |root| {
                root.on_drag_move::<ExternalPaths>(cx.listener(
                    |s, drag: &DragMoveEvent<ExternalPaths>, w, cx| {
                        let hover = !w.has_active_dialog(cx)
                            && !w.has_active_sheet(cx)
                            && drag.bounds.contains(&drag.event.position);
                        let next = hover.then(|| dropped_pack(drag.drag(cx)).map(|_| ()));
                        if s.pack_drop_hint != next {
                            s.pack_drop_hint = next;
                            cx.notify();
                        }
                    },
                ))
                .on_file_drop_exit(cx.listener(|s, _, _, cx| {
                    if s.pack_drop_hint.take().is_some() {
                        cx.notify();
                    }
                }))
                .can_drop(|item, w, cx| {
                    item.is::<ExternalPaths>()
                        && !w.has_active_dialog(cx)
                        && !w.has_active_sheet(cx)
                })
                .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                    s.pack_drop_hint = None;
                    if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                        match dropped_pack(paths) {
                            Ok(path) => s.open_import(path.to_owned(), w, cx),
                            Err(e) => w.push_notification(e, cx),
                        }
                    }
                    cx.notify();
                }))
            })
            .children(hint.map(|hint| drop_overlay(hint, cx)))
    }
}

fn drop_overlay(hint: Result<(), &'static str>, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let (title, detail) = match hint {
        Ok(()) => (
            "松开以导入整合包",
            "将打开导入确认，可先核对文件和保留选项；不会自动安装。",
        ),
        Err(e) => ("无法导入这项内容", e),
    };
    div()
        .id("modpack-drop-hint")
        .role(Role::Status)
        .aria_label(title)
        .test_support()
        .absolute()
        .inset_0()
        .bg(t.background.opacity(0.76))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .rounded(px(12.))
                .border_1()
                .border_color(t.primary.opacity(0.7))
                .bg(t.secondary)
                .px_8()
                .py_6()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.primary)
                        .child(title),
                )
                .child(div().text_sm().text_color(t.muted_foreground).child(detail)),
        )
}
impl Import {
    fn new(
        service: Arc<AppService>,
        runtime: Handle,
        owner: WeakEntity<Desktop>,
        initial_path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("选择或粘贴 .mrpack、.zip 或 .json 文件路径")
                .default_value(initial_path)
        });
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("留空使用整合包自带的名称"));
        let sub = cx.subscribe(&path, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.path_changed(cx)
            }
        });
        let mut panel = Self {
            service,
            runtime,
            path,
            name,
            owner,
            window: w.window_handle(),
            keep: false,
            revision: 0,
            manual: None,
            reserve: None,
            cost: None,
            estimating: false,
            busy: false,
            picking: false,
            error: None,
            timer: None,
            _sub: sub,
        };
        panel.path_changed(cx);
        panel
    }
    fn path(&self, cx: &App) -> PathBuf {
        PathBuf::from(self.path.read(cx).value().trim())
    }
    fn path_changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.keep = false;
        self.cost = None;
        self.reserve = None;
        self.estimating = false;
        self.error = None;
        self.timer = None;
        self.manual = None;
        let path = self.path(cx);
        let rev = self.revision;
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mrpack") || e.eq_ignore_ascii_case("zip"))
        {
            let rt = self.runtime.clone();
            cx.spawn(async move |v, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if !v.read_with(cx, |s, _| s.revision == rev).unwrap_or(false) {
                    return;
                }
                let notice = rt
                    .spawn_blocking(move || AppService::pack_manual_notice(&path))
                    .await
                    .ok()
                    .flatten();
                let _ = v.update(cx, |s, cx| {
                    if s.revision == rev {
                        s.manual = notice;
                        cx.notify()
                    }
                });
            })
            .detach();
        }
        cx.notify()
    }

    fn set_keep(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.keep = keep;
        self.reserve = None;
        self.timer = None;
        let rev = self.revision;
        let path = self.path(cx);
        if keep && !path.as_os_str().is_empty() {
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
                    if rev == s.revision && s.keep {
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
            .child(crate::ui::note("只导入你信任的整合包。安装器、模组和随包 Java 可能以你的权限读写本机文件。",cx))
            .child({
                // A long path input often shows only the directory prefix.
                let file = path.file_name().and_then(|n| n.to_str())
                    .map_or_else(|| "整合包文件".to_owned(), |name| format!("整合包文件　{name}"));
                crate::ui::row().gap_3().p_3().bg(cx.theme().accent).rounded(px(11.))
                    .child(crate::ui::icon(assets::IconName::Package).text_color(cx.theme().primary))
                    .child(div().id("pack-file-name").role(Role::Status).test_support()
                        .aria_label(file.clone()).min_w_0().flex_1().font_weight(FontWeight::SEMIBOLD)
                        .truncate().child(file.clone()).tooltip(move|w,cx|component::tooltip::Tooltip::new(file.clone()).build(w,cx)))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.path)
                                .aria_label("整合包文件路径")
                                .disabled(self.busy || self.picking),
                        ),
                    )
                    .child(
                        Button::new("pack-browse")
                            .outline()
                            .label("选择文件")
                            .disabled(self.busy || self.picking)
                            .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
                    ),
            )
            .children(self.manual.clone().map(|text|div().text_sm().child(text)))
            .child("版本名称（可选）")
            .child(
                Input::new(&self.name)
                    .aria_label("版本名称（可选）")
                    .disabled(self.busy),
            )
            .when(has, |d| {
                d.when(pack, |d| {
                    if let Some(cost) = &self.cost {
                        d.child(div().text_sm().child(cost.clone()))
                    } else {
                        d.child(
                            Button::new("pack-cost")
                                .tooltip("按清单和已有文件估算后续下载量。核对可能联网，不会开始安装。")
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
                        .tooltip("多占用一部分磁盘，方便以后离线修复。取消勾选仍可正常导入，也不会删除你选中的原文件。")
                        .label("在本机保留原包和可核对的修复材料")
                        .checked(self.keep)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, v, _, cx| s.set_keep(*v, cx))),
                )
                .when(self.keep, |d| {
                    d.child(
                        div()
                            .id("keep-material-estimate")
                            .role(Role::Status)
                            .test_support()
                            .text_sm()
                            .text_color(mute)
                            .child(format!(
                                "{}以后即使原链接失效，也能补回留有副本的 Mod 和资源包。",
                                self.reserve.as_deref().unwrap_or("正在估算额外空间…")
                            )),
                    )
                })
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
