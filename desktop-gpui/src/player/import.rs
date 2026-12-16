//! Home's local-pack confirmation. Estimation never creates a task; only the
//! explicit confirmation hands a durable recipe to the shared installer.
use super::super::{Desktop, Event};
use crate::file_work::FileWork;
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
use ylmcl_app::AppService;
use ylmcl_contract::{
    DownloadRecipe, ImportModpackRequest, LocalPackDownloadRequest,
    player::{PlayerRequest, PlayerResult},
};
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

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
    recognized: Option<(PathBuf, &'static str)>,
    service: Arc<AppService>,
    files: FileWork,
    path: Entity<InputState>,
    edit_path: bool,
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
        self.import_with_hint(initial_path, None, w, cx)
    }

    pub(crate) fn import_with_hint(
        &self,
        initial_path: String,
        hint: Option<&'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let s = self.service.clone();
        let rt = self.files.clone();
        let form = cx.new(|cx| {
            let mut import = Import::new(s, rt, owner, initial_path, w, cx);
            import.recognized = hint.map(|label| (import.path(cx), label));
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
}
impl Import {
    fn new(
        service: Arc<AppService>,
        files: FileWork,
        owner: WeakEntity<Desktop>,
        initial_path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let edit_path = initial_path.is_empty();
        let path = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("也可以粘贴 .mrpack、.zip 或 .json 的完整路径")
                .default_value(initial_path)
        });
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("留空使用整合包自带的名称"));
        let sub = cx.subscribe(&path, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.path_changed(cx)
            }
        });
        let mut panel = Self {
            recognized: None,
            service,
            files,
            path,
            edit_path,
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
        if self
            .recognized
            .as_ref()
            .is_some_and(|(p, _)| *p != self.path(cx))
        {
            self.recognized = None;
        }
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
            let rt = self.files.clone();
            cx.spawn(async move |v, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if !v.read_with(cx, |s, _| s.revision == rev).unwrap_or(false) {
                    return;
                }
                let notice = rt
                    .run(move || AppService::pack_manual_notice(&path))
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
            let rt = self.files.clone();
            self.timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let size = rt
                    .run(move || AppService::pack_reserve_estimate(&path))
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
                                s.edit_path = false;
                                s.path.update(cx, |p, cx| {
                                    p.set_value(path.display().to_string(), w, cx)
                                });
                                // Programmatic changes do not emit InputEvent::Change.
                                s.recognized=None;
                                s.path_changed(cx);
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
        let files = self.files.clone();
        cx.spawn(async move|v,cx|{
            let result=files.run_async(async move {svc.player_tool(PlayerRequest::PackCost {archive}).await}).await.and_then(|r|r.map_err(|e|e.message));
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
        let task = self.files.run(move || {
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
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.path(cx);
        let has = !path.as_os_str().is_empty();
        let pack = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mrpack") || e.eq_ignore_ascii_case("zip"));
        let mute = cx.theme().muted_foreground;
        let disabled = self.busy || self.picking;
        let show_path = self.edit_path || !has;
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let full = path.display().to_string();
        let content=div()
            .flex()
            .flex_col()
            .gap_3()
            .child(crate::intake::form_target(cx,|s,paths:&ExternalPaths,w,cx|{
                if s.busy||s.picking||!s.path(cx).as_os_str().is_empty(){return}
                let revision=s.revision;
                crate::intake::modal_file(paths,&s.files,w,cx,move|s,kind,path,w,cx|{
                    if s.busy||s.picking||s.revision!=revision||!s.path(cx).as_os_str().is_empty(){return}
                    if let ylmcl_app::intake::Kind::Pack(pack)=kind{
                        s.path.update(cx,|p,cx|p.set_value(path.display().to_string(),w,cx));
                        s.edit_path=false;
                        s.recognized=Some((path,crate::intake::label(pack)));
                        s.path_changed(cx);
                    }else{s.error=Some("这里接受整合包。其他内容请关闭此窗口后再拖入。".to_owned());}
                    cx.notify();
                })
            }))
            .child(crate::ui::row().gap_2().p_3().bg(cx.theme().secondary).rounded(px(12.))
                .child(crate::ui::icon(assets::IconName::Package).size(px(23.)).text_color(cx.theme().primary))
                .child(crate::ui::column().flex_1().min_w_0().gap_1()
                    .when_else(has, |d|d
                       .child(div().id("pack-file-name").role(Role::Status).test_support()
                        .aria_label(file.clone()).min_w_0().font_weight(FontWeight::SEMIBOLD)
                        .truncate().child(file).tooltip(move|w,cx|component::tooltip::Tooltip::new(full.clone()).build(w,cx)))
                       .child(crate::ui::row().gap_2()
                          .children(self.recognized.as_ref().map(|&(_,format)|div().id("pack-recognized").role(Role::Status)
                            .test_support().aria_label(format).child(crate::ui::tag(format,cx.theme().primary))))
                          .child(Button::new("pack-edit-path").ghost().label(if show_path {"收起路径"}else{"查看路径"})
                            .tooltip("查看、复制或修改完整文件路径。")
                            .disabled(disabled).on_click(cx.listener(|s,_,w,cx|{
                                s.edit_path = !s.edit_path;
                                if s.edit_path{
                                    let f=s.path.read(cx).focus_handle(cx);
                                    w.defer(cx,move |w,cx|f.focus(w,cx));
                                }
                                cx.notify()
                            })))),
                       |d|d.child(div().font_weight(FontWeight::SEMIBOLD).child("拖入整合包"))
                            .child(crate::ui::note("支持整合包和分发清单",cx))))
                .child(Button::new("pack-browse").outline()
                    .label(if has {"更换文件…"}else{"选择文件…"})
                    .disabled(disabled).on_click(cx.listener(|s, _, _, cx| s.choose(cx)))))
            .when(show_path,|d|d.child(Input::new(&self.path).aria_label("整合包文件路径").disabled(disabled)))
            .children(self.manual.clone().map(|text|div().text_sm().child(text)))
            .child(crate::ui::row().child("游戏名称").child(crate::ui::note("选填",cx)))
            .child(
                Input::new(&self.name)
                    .aria_label("游戏名称（选填）")
                    .disabled(self.busy),
            )
            .when(has, |d| {
                d.child(crate::ui::row().gap_2().flex_wrap().justify_between().when(pack, |d| {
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
                                    "估算下载量"
                                })
                                .disabled(self.estimating || self.busy)
                                .on_click(cx.listener(|s, _, _, cx| s.estimate(cx))),
                        )
                    }
                })
                .child(
                    Checkbox::new("keep-material")
                        .tooltip("多占用一部分磁盘，方便以后离线修复。取消勾选仍可正常导入，也不会删除你选中的原文件。")
                        .label("保留原包和离线修复材料")
                        .checked(self.keep)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, v, _, cx| s.set_keep(*v, cx))),
                ))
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
            .child(crate::ui::note("只安装可信来源的整合包。安装器、模组和随包 Java 可能以你的权限读写本机文件。",cx))
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_sm().text_color(cx.theme().danger).child(e)),
            );
        crate::ui::column()
            .gap_3()
            .child(
                div()
                    .id("pack-body")
                    .max_h((w.viewport_size().height - px(206.)).max(px(182.)))
                    .overflow_y_scroll()
                    .pr_1()
                    .child(content),
            )
            .child(
                crate::ui::row()
                    .flex_wrap()
                    .justify_end()
                    .child(
                        div()
                            .flex_1()
                            .child(crate::ui::note("新建一份游戏，保留已有游戏。", cx)),
                    )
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
