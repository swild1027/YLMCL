use super::*;
use gpui_kit::component::{WindowExt, notification::Notification};
use ylmcl_contract::ServerShelfChoice;
use std::collections::HashSet;

pub(super) struct Library {
    items: Option<Items>,
    planned: Result<HashSet<String>, String>,
    error: Option<String>,
    removing: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    items: Vec<Saved>,
    issues: Vec<String>,
    last_failure: Option<String>,
}

#[derive(Deserialize)]
struct Saved {
    key: String,
    title: String,
    choice: ServerShelfChoice,
    available: bool,
    #[serde(rename = "iconUrl")]
    icon_url: Option<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
pub(super) struct Progress {
    key: String,
    task: u64,
    name: String,
    phase: String,
    downloaded: u64,
    total: Option<u64>,
}

#[derive(Deserialize)]
struct Activity {
    active: Vec<Progress>,
}

impl Intake {
    pub(super) fn observe_extensions(&mut self, cx: &mut Context<Self>) {
        if self.extensions.watch.is_some() {
            return;
        }
        let transfers = self.extensions.transfers.clone();
        let mut signal = transfers.observe_activity();
        let svc = self.service.clone();
        let data = self.data.clone();
        let rt = self.runtime.clone();
        self.extensions.watch = Some(cx.spawn(async move |view, cx| {
            loop {
                let (svc, data, transfers) = (svc.clone(), data.clone(), transfers.clone());
                let reader = rt.spawn(async move {
                    decode::<Activity>(
                        suite_resources::handle(
                            &svc,
                            &transfers,
                            data,
                            json!({"op":"extensionActivity"}),
                        )
                        .await?,
                        "extensionActivity",
                    )
                });
                let r = reader.await.map_err(|e| e.to_string()).and_then(|r| r);
                if view
                    .update(cx, |s, cx| {
                        if s.page != Some(Page::Resources) {
                            return;
                        }
                        match r {
                            Ok(v) if s.extensions.active != v.active => {
                                s.extensions.active = v.active;
                                cx.notify();
                            }
                            Err(e) => {
                                s.extensions.note = Some(Err(e));
                                cx.notify();
                            }
                            _ => {}
                        }
                    })
                    .is_err()
                {
                    break;
                }
                if signal.changed().await.is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn read_extension_library(&mut self, cx: &mut Context<Self>) {
        let (svc, data, transfers) = (
            self.service.clone(),
            self.data.clone(),
            self.extensions.transfers.clone(),
        );
        let target = self
            .extensions
            .target
            .id
            .clone()
            .filter(|_| !self.extensions.target.remote);
        self.load(
            async move {
                let pending = async {
                    match target {
                        Some(id) => tokio::task::spawn_blocking({
                            let data = data.clone();
                            move || request(&data, json!({"op":"pending","id":id}))
                        })
                        .await
                        .map_err(|e| e.to_string())?,
                        None => Ok(Value::Null),
                    }
                };
                let items = async {
                    decode::<Items>(
                        suite_resources::handle(
                            &svc,
                            &transfers,
                            data.clone(),
                            json!({"op":"extensionLibrary","includeHangar":true}),
                        )
                        .await?,
                        "extensionLibrary",
                    )
                };
                Ok(tokio::join!(items, pending))
            },
            |s, r, _, cx| {
                let library = &mut s.extensions.library;
                match r {
                    Ok((items, pending)) => {
                        match items {
                            Ok(items) => {
                                library.items = Some(items);
                                library.error = None;
                            }
                            Err(e) => library.error = Some(e),
                        }
                        library.planned = pending.map(|p| {
                            p["changes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|row| {
                                    matches!(row["kind"].as_str(), Some("install" | "modInstall"))
                                })
                                .filter_map(|row| row["choice"]["sha1"].as_str().map(str::to_owned))
                                .collect()
                        });
                    }
                    Err(e) => library.error = Some(e),
                }
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn extension_action(
        &mut self,
        request: Value,
        feedback: String,
        cx: &mut Context<Self>,
    ) {
        if self.extensions.writing {
            return;
        }
        let transfer = matches!(request["op"].as_str(), Some("extensionAcquire" | "extensionAcquireHangar"));
        let draft = request["stage"] == true || request["op"] == "extensionStage";
        self.extensions.writing = true;
        self.extensions.note = None;
        let (svc, data, transfers) = (
            self.service.clone(),
            self.data.clone(),
            self.extensions.transfers.clone(),
        );
        let work = self
            .runtime
            .spawn(async move { suite_resources::handle(&svc, &transfers, data, request).await });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.extensions.writing = false;
                let toast = match &result {
                    Ok(value) if value["cancelled"] != true && (transfer || draft) => {
                        let title = match (transfer, draft) {
                            (true, true) => "下载完成 · 已加入待安装",
                            (true, false) => "服务器资源下载完成",
                            (false, _) => "已加入待安装",
                        };
                        Some(Notification::success(feedback.clone()).title(title))
                    }
                    Err(error) if transfer && error.starts_with("文件已下载，但未加入维护：") => {
                        Some(Notification::warning(error.clone()).title("下载完成 · 未加入待安装"))
                    }
                    _ => None,
                };
                if let Some(toast) = toast {
                    let window = s.window;
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| w.push_notification(toast, cx));
                    });
                }
                s.extensions.note = Some(result.map(|r| {
                    if r["cancelled"] == true {
                        "已取消下载，没有新增文件或安装计划。".into()
                    } else {
                        feedback
                    }
                }));
                if s.page == Some(Page::Resources) && s.extensions.saved {
                    s.read_extension_library(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn extension_control(
        &mut self,
        key: String,
        task: u64,
        action: &'static str,
        cx: &mut Context<Self>,
    ) {
        let (svc, data, transfers) = (
            self.service.clone(),
            self.data.clone(),
            self.extensions.transfers.clone(),
        );
        let work = self.runtime.spawn(async move {
            suite_resources::handle(
                &svc,
                &transfers,
                data,
                json!({"op":"extensionControl","key":key,"task":task,"action":action}),
            )
            .await
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            if let Err(e) = result {
                let _ = view.update(cx, |s, cx| {
                    s.extensions.note = Some(Err(e));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn reveal_extension(&mut self, key: String, cx: &mut Context<Self>) {
        let work = self
            .runtime
            .spawn(suite_resources::reveal(self.data.clone(), key));
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| match result {
                Ok(item) => cx.reveal_path(item.path()),
                Err(e) => {
                    s.extensions.note = Some(Err(e));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn progress_view(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.extensions.active.iter().map(|p| {
                let status = match p.phase.as_str() {
                    "paused" => "已暂停",
                    "downloading" => "下载中",
                    "staging" => "正在加入安装计划",
                    "saving" => "正在保存",
                    "cancelling" => "正在取消",
                    _ => "正在校验",
                };
                let mut actions = div().flex().gap_2();
                if !matches!(p.phase.as_str(), "saving" | "staging" | "cancelling") {
                    let paused = p.phase == "paused";
                    for (wire, label) in [
                        (
                            if paused { "resume" } else { "pause" },
                            if paused {
                                "继续下载"
                            } else {
                                "暂停下载"
                            },
                        ),
                        ("cancel", "取消下载"),
                    ] {
                        let key = p.key.clone();
                        let task = p.task;
                        actions = actions.child(
                            Button::new(SharedString::from(format!(
                                "extension:{wire}:{key}:{task}"
                            )))
                            .outline()
                            .label(label)
                            .on_click(cx.listener(
                                move |s, _, _, cx| s.extension_control(key.clone(), task, wire, cx),
                            )),
                        );
                    }
                }
                panel(cx)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(p.name.clone())
                                    .child(hint(status, cx)),
                            )
                            .child(actions),
                    )
                    .children(p.total.filter(|total| *total > 0).map(|total| {
                        let ratio = ((p.downloaded as f64 / total as f64).min(1.)) as f32;
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().h(px(5.)).rounded_full().bg(t.muted).child(
                                    div()
                                        .h_full()
                                        .w(relative(ratio))
                                        .bg(t.primary)
                                        .rounded_full(),
                                ),
                            )
                            .child(hint(
                                format!(
                                    "{:.1} / {:.1} MiB",
                                    p.downloaded as f64 / 1048576.,
                                    total as f64 / 1048576.
                                ),
                                cx,
                            ))
                    }))
            }))
    }

    pub(super) fn saved_view(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let e = &self.extensions;
        let l = &e.library;
        let t = cx.theme().clone();
        let mut body = div()
            .id("server-resource-shelf")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pb_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(subtitle("本机已下载"))
                            .child(
                                Button::new("reload-host-receipts")
                                    .outline()
                                    .label("刷新")
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.read_extension_library(cx)),
                                    ),
                            ),
                    )
                    .child(hint("各台服共用这份下载库。下载不等于已经装进服务器。", cx))
                    .when(e.target.id.is_none(), |d| {
                        d.child(
                            div().flex().child(
                                Button::new("source-lib-open")
                                    .outline()
                                    .label("选择或接入服务器")
                                    .on_click(cx.listener(|s, _, _, cx| s.go(Tab::Library, cx))),
                            ),
                        )
                    }),
            );
        if let Some(err) = &l.error {
            body = body.child(error("server-download-error", err, cx));
        }
        if let Err(err) = &l.planned {
            body = body.child(error(
                "server-download-pending-error",
                &format!("未能读取安装计划：{err}。下载文件仍可管理。"),
                cx,
            ));
        }
        let Some(items) = &l.items else {
            return if l.error.is_none() {
                body.child(hint("正在读取本机下载记录…", cx))
            } else {
                body
            };
        };
        if let Some(err) = &items.last_failure {
            body = body.child(error("server-last-download-error", err, cx));
        }
        body = body.children(items.issues.iter().enumerate().map(|(i, err)| {
            div()
                .id(("server-receipt-warning", i))
                .role(Role::Alert)
                .text_color(t.danger)
                .child(err.clone())
        }));
        if items.items.is_empty() && e.active.is_empty() {
            return body.child(hint(
                "还没有下载文件。到「发现资源」选择一个发行版即可。",
                cx,
            ));
        }
        body.child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .py_3()
                .children(items.items.iter().map(|row| self.saved_entry(row, cx))),
        )
    }

    fn saved_entry(&self, row: &Saved, cx: &mut Context<Self>) -> Div {
        let e = &self.extensions;
        let choice = &row.choice;
        let key = row.key.clone();
        let staged = e
            .library
            .planned
            .as_ref()
            .is_ok_and(|items| items.contains(choice.sha1()));
        let target = e
            .target
            .id
            .as_deref()
            .zip(e.target.version.as_deref())
            .filter(|(_, game)| {
                e.target.loader_compatible(choice.loader()) && e.library.planned.is_ok()
                    && (!matches!(choice, ServerShelfChoice::Hangar(_)) || choice.game_version() == Some(*game))
            });
        let item_action = |op: &str| json!({"op":op,"key":key});
        let mut controls = div().flex().flex_wrap().gap_2().child(
            Button::new(SharedString::from(format!("locate-saved:{key}")))
                .outline()
                .label("定位文件")
                .disabled(!row.available)
                .on_click(cx.listener({
                    let key = key.clone();
                    move |s, _, _, cx| s.reveal_extension(key.clone(), cx)
                })),
        );
        if !row.available {
            let request = match choice {
                ServerShelfChoice::Hangar(c) => json!({"op":"extensionAcquireHangar","selection":c.hangar}),
                ServerShelfChoice::Legacy(c) => json!({"op":"extensionAcquire","choice":c}),
            };
            controls = controls.child(
                Button::new(SharedString::from(format!("repair-saved:{key}")))
                    .outline()
                    .label("重新下载")
                    .disabled(e.writing)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.extension_action(request.clone(), "已重新下载并校验。".into(), cx)
                    })),
            );
        } else if staged {
            controls = controls.child(
                Button::new(SharedString::from(format!("view-saved-plan:{key}")))
                    .outline()
                    .label("查看或撤回计划")
                    .on_click(cx.listener(|s, _, _, cx| s.go(Tab::Changes, cx))),
            );
        } else if let Some((id, game)) = target {
            let request = json!({"op":"extensionStage","key":key,"id":id,"game":game});
            controls = controls.child(
                Button::new(SharedString::from(format!("stage-saved:{key}")))
                    .primary()
                    .label(if Some(game) == choice.game_version() {
                        "准备安装"
                    } else {
                        "核对版本并准备安装"
                    })
                    .disabled(e.writing)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.extension_action(
                            request.clone(),
                            "已加入待执行改动，尚未安装。".into(),
                            cx,
                        )
                    })),
            );
        }
        controls = controls.child(
            Button::new(SharedString::from(format!("remove-saved:{key}")))
                .ghost()
                .label("移除下载")
                .disabled(e.writing)
                .on_click(cx.listener({
                    let key = key.clone();
                    move |s, _, _, cx| {
                        s.extensions.library.removing = Some(key.clone());
                        cx.notify();
                    }
                })),
        );
        panel(cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(self.project_badge(row.icon_url.as_deref(), &row.title, px(46.), cx))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(subtitle(row.title.clone()))
                            .child(choice.file_name().to_owned()),
                    ),
            )
            .child(hint(
                format!(
                    "{} · {} · 下载时匹配 Minecraft {}{}",
                    match choice { ServerShelfChoice::Hangar(_) => "Hangar", ServerShelfChoice::Legacy(c) => super::super::feed::source_name(c.source) },
                    loader_label(choice.loader()),
                    choice.game_version().unwrap_or("未筛选"),
                    if !row.available {
                        " · 文件已移除"
                    } else if staged {
                        " · 已列入本服的安装计划"
                    } else {
                        ""
                    }
                ),
                cx,
            ))
            .when(target.is_none(), |d| {
                d.child(hint(
                    if choice.loader() == "datapack" {
                        "数据包不会被自动放进任何世界。"
                    } else if e.target.remote {
                        "远程面板仅下载到本机，可定位后自行从面板上传。"
                    } else if e.target.id.is_none() {
                        "接入兼容服务器后可复用这份下载。"
                    } else {
                        "当前服务器的平台、版本或计划还无法确认，暂不准备安装。"
                    },
                    cx,
                ))
            })
            .child(controls)
            .when(e.library.removing.as_ref() == Some(&key), |d| {
                let request = item_action("extensionRemove");
                d.child(hint(
                    format!(
                        "仅移除本机下载库中的 {}。已安装文件和待安装计划不变。",
                        choice.file_name()
                    ),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("keep-server-download")
                                .outline()
                                .label("保留文件")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.extensions.library.removing = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("confirm-remove-server-download")
                                .danger()
                                .label("确认移除下载")
                                .disabled(e.writing)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.extensions.library.removing = None;
                                    s.extension_action(
                                        request.clone(),
                                        "已从本机下载库移除。".into(),
                                        cx,
                                    );
                                })),
                        ),
                )
            })
    }
}
impl Default for Library {
    fn default() -> Self {
        Self {
            items: None,
            planned: Ok(HashSet::new()),
            error: None,
            removing: None,
        }
    }
}
