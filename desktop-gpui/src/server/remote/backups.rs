use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Backups {
    page: u64,
    list: Option<Result<List, String>>,
    receipt_issue: Option<String>,
    requested: Option<String>,
    folders: Vec<String>,
    folder_page: u64,
    folder_more: bool,
    chosen: BTreeSet<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    rows: Vec<Backup>,
    can_create: bool,
    has_next: bool,
    total: Option<u64>,
    limit: Option<u64>,
}
#[derive(Deserialize)]
struct Backup {
    id: Option<String>,
    name: String,
    state: String,
    time: Option<Value>,
    bytes: Option<u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Folders {
    rows: Vec<Folder>,
    has_next: bool,
}
#[derive(Deserialize)]
struct Folder {
    name: String,
}

impl Session {
    pub(super) fn read_backups(&mut self, page: u64, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        let pipe = self.pipe.clone();
        let id = self.row.id.clone();
        let requested = self
            .backups
            .requested
            .clone()
            .filter(|_| self.native_backup());
        let task = pipe.call::<List>("panelBackupList", json!({"id":id,"page":page}));
        let turn = self.generation;
        self.reading = true;
        cx.spawn(async move |view, cx| {
            let mut result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let mut receipt_issue = None;
            if let (Ok(list), Some(requested)) = (&mut result, requested)
                && !list.rows.iter().any(|r| r.id.as_ref() == Some(&requested))
            {
                let rec = pipe
                    .call::<Backup>("panelBackupReceipt", json!({"id":id,"backupId":requested}))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                match rec {
                    Ok(row) => list.rows.insert(0, row),
                    Err(e) => receipt_issue = Some(e),
                }
            }
            let _ = view.update(cx, |s, cx| {
                if s.generation != turn {
                    return;
                }
                s.reading = false;
                s.backups.receipt_issue = receipt_issue;
                if result.is_ok() {
                    s.backups.page = page;
                }
                let folders = !s.native_backup()
                    && s.backups.folder_page == 0
                    && result.as_ref().is_ok_and(|v| v.can_create);
                s.backups.list = Some(result);
                if folders {
                    s.read_folders(1, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn read_folders(&mut self, page: u64, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        let task = self.pipe.call::<Folders>(
            "panelBackupList",
            json!({"id":self.row.id,"page":page,"folders":true}),
        );
        self.reading = true;
        let turn = self.generation;
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.generation != turn {
                    return;
                }
                s.reading = false;
                match r {
                    Ok(r) => {
                        s.backups.folder_page = page;
                        s.backups.folder_more = r.has_next;
                        if page == 1 {
                            s.backups.folders.clear();
                            s.backups.chosen.clear();
                        }
                        for row in r.rows {
                            if !s.backups.folders.contains(&row.name) {
                                s.backups.folders.push(row.name);
                            }
                        }
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn create_panel_backup(&mut self, cx: &mut Context<Self>) {
        let native = self.native_backup();
        if self.writing
            || self.reading
            || !self
                .backups
                .list
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|r| r.can_create)
            || !native && self.backups.chosen.is_empty()
        {
            return;
        }
        let name = format!(
            "{} · {}",
            self.row.name,
            chrono::Local::now().format("%Y-%m-%d %H:%M")
        );
        let task = self.pipe.call::<Value>(
            "panelCreateBackup",
            json!({
                "id":self.row.id,"requestId":intent(),"folders":self.backups.chosen,"name":name,
            }),
        );
        self.writing = true;
        self.notice = None;
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                s.notice = Some(match r {
                    Ok(row) => {
                        s.backups.requested = row["id"]
                            .as_str()
                            .or_else(|| row["name"].as_str())
                            .map(str::to_owned);
                        let label = row["name"].as_str().unwrap_or("备份任务");
                        Ok(format!("面板已接受 · {label}。完成情况以面板回执为准。"))
                    }
                    Err(e) => Err(e),
                });
                if s.visible && s.page == Page::Backups {
                    s.read_backups(1, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn backup_view(&self, cx: &mut Context<Self>) -> Div {
        let native = self.native_backup();
        let data = &self.backups;
        let locked = self.reading || self.writing;
        let title = if native {
            "翼龙原生备份"
        } else {
            "MCSManager 存档归档"
        };
        let mut actions = div().flex().flex_wrap().gap_2().child(
            Button::new("panel-refresh-backups")
                .outline()
                .label("刷新清单")
                .disabled(locked)
                .on_click(cx.listener(|s, _, _, cx| s.read_backups(s.backups.page.max(1), cx))),
        );
        let mut body=surface(cx).child(heading(title)).child(small(
            if native{"由面板执行并占用面板配额。本机不下载整服，也不对远端备份做分块去重。"}
            else{"远端将所选目录压缩为 ZIP。只在面板确认停服时提交，请保持停服；ZIP 可见不代表内容已验证。"},cx));
        let Some(Ok(list)) = &data.list else {
            return body
                .child(actions)
                .children(
                    data.list
                        .as_ref()
                        .and_then(|r| r.as_ref().err())
                        .map(|e| inline_notice(&Err(e.clone()), cx)),
                )
                .when(self.reading, |d| d.child(small("正在读取面板备份…", cx)));
        };
        if list.can_create {
            actions = actions.child(
                Button::new("panel-create-backup")
                    .primary()
                    .label(if native {
                        "创建面板备份"
                    } else {
                        "提交停服 ZIP 归档"
                    })
                    .disabled(locked || !native && data.chosen.is_empty())
                    .on_click(cx.listener(|s, _, _, cx| s.create_panel_backup(cx))),
            );
            if !native {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(small("选择存档目录", cx))
                        .children(data.folders.iter().map(|name| {
                            let name = name.clone();
                            Checkbox::new(SharedString::from(format!("panel-folder:{name}")))
                                .label(name.clone())
                                .disabled(locked)
                                .checked(data.chosen.contains(&name))
                                .on_click(cx.listener(move |s, on, _, cx| {
                                    if *on {
                                        s.backups.chosen.insert(name.clone());
                                    } else {
                                        s.backups.chosen.remove(&name);
                                    }
                                    cx.notify();
                                }))
                        }))
                        .when(data.folder_more || data.folder_page == 0, |d| {
                            d.child(
                                div().flex().child(
                                    Button::new("panel-more-folders")
                                        .outline()
                                        .label(if data.folder_page == 0 {
                                            "读取目录"
                                        } else {
                                            "更多目录"
                                        })
                                        .disabled(locked)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.read_folders(s.backups.folder_page + 1, cx)
                                        })),
                                ),
                            )
                        }),
                );
            }
        } else {
            body = body.child(small(
                if !self.row.panel.backup_write {
                    "当前只允许查看。要创建备份，请到「概况」的「管理连接」里更新权限。"
                } else if native {
                    "面板权限或剩余配额不足，不能创建备份。"
                } else {
                    "面板尚未确认停服，不能创建 ZIP。"
                },
                cx,
            ));
        }
        let page = data.page;
        for (enabled, target, id, label) in [
            (
                page > 1,
                page.saturating_sub(1),
                "panel-backup-prev",
                "上一页",
            ),
            (list.has_next, page + 1, "panel-backup-next", "下一页"),
        ] {
            if enabled {
                actions = actions.child(
                    Button::new(id)
                        .outline()
                        .label(label)
                        .disabled(locked)
                        .on_click(cx.listener(move |s, _, _, cx| s.read_backups(target, cx))),
                );
            }
        }
        body.children(list.limit.map(|limit| {
            small(
                format!(
                    "面板配额：{} / {limit}",
                    list.total.map_or_else(|| "未知".into(), |n| n.to_string())
                ),
                cx,
            )
        }))
        .child(actions)
        .children(
            data.receipt_issue
                .as_ref()
                .map(|e| inline_notice(&Err(format!("未能读取本次备份回执：{e}")), cx)),
        )
        .when(list.rows.is_empty(), |d| {
            d.child(small("这一页没有备份记录。", cx))
        })
        .children(list.rows.iter().map(|r| {
            let name = &r.name;
            let state = match r.state.as_str() {
                "pending" => "进行中",
                "complete" => "面板报告已完成",
                "failed" => "面板报告失败",
                "visible" => "ZIP 文件可见 · 内容未校验",
                _ => "未知状态",
            };
            let now = data
                .requested
                .as_deref()
                .is_some_and(|id| id == r.id.as_deref().unwrap_or(name));
            let mut info = vec![state.to_owned()];
            if let Some(time) = r.time.as_ref().filter(|v| !v.is_null()) {
                info.push(
                    time.as_str()
                        .map(|raw| {
                            chrono::DateTime::parse_from_rfc3339(raw).map_or_else(
                                |_| raw.to_owned(),
                                |t| {
                                    t.with_timezone(&chrono::Local)
                                        .format("%Y-%m-%d %H:%M")
                                        .to_string()
                                },
                            )
                        })
                        .unwrap_or_else(|| time.to_string()),
                );
            }
            if let Some(bytes) = r.bytes {
                info.push(crate::transfers::bytes(bytes));
            }
            div()
                .py_3()
                .border_t_1()
                .border_color(cx.theme().border)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(now, |d| d.text_color(cx.theme().primary))
                        .child(if now {
                            format!("本次 · {name}")
                        } else {
                            name.clone()
                        }),
                )
                .child(small(info.join(" · "), cx))
        }))
    }
}
