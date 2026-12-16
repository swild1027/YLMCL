use super::*;
use crate::ui;
use gpui_kit::assets::IconName;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
};
use ylmcl_contract::VersionScanState;

fn status(id: &'static str, text: String, alert: bool, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(if alert { Role::Alert } else { Role::Status })
        .aria_label(text.clone())
        .test_support()
        .text_sm()
        .text_color(if alert {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        })
        .child(text)
}

impl Discovery {
    fn scan_tools(&self, cx: &Context<Self>) -> Div {
        let locked = self.scan_id.is_some() || self.busy;
        let t = cx.theme();
        let option = |key: &'static str, glyph, label: &'static str, hint: &'static str| {
            Button::new(key)
                .outline()
                .disabled(locked)
                .flex_1()
                .min_w_0()
                .p_0()
                .h(px(84.))
                .when(key == "scan-known-roots", |b| {
                    b.bg(t.primary.opacity(0.09))
                        .border_color(t.primary.opacity(0.34))
                })
                .rounded(px(11.))
                .child(
                    ui::row()
                        .w_full()
                        .gap_3()
                        .px(px(14.))
                        .child(ui::icon(glyph).size(px(21.)).text_color(t.primary))
                        .child(
                            ui::column()
                                .min_w_0()
                                .gap_1()
                                .items_start()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(label),
                                )
                                .child(ui::note(hint, cx).truncate()),
                        ),
                )
        };
        ui::row()
            .w_full()
            .gap_3()
            .child(
                option(
                    "scan-known-roots",
                    IconName::Compass,
                    "快速查找",
                    "先看常用的安装位置",
                )
                .tooltip(
                    "查看常见的 Minecraft 和第三方启动器目录。范围有限，找不到时可以选择磁盘。",
                )
                .on_click(cx.listener(|s, _, _, cx| s.start(GameSearchRequest::Common, cx))),
            )
            .child(
                option(
                    "scan-folder",
                    IconName::FolderSearch,
                    "选择文件夹",
                    "检查一个文件夹和子目录",
                )
                .tooltip("适合便携整合包、自定义安装位置或移动硬盘。不会自动接入。")
                .on_click(cx.listener(|s, _, _, cx| s.pick_root(true, cx))),
            )
            .child(
                option(
                    "scan-fixed-disks",
                    IconName::HardDrive,
                    "选择磁盘",
                    "从一个或多个磁盘查找",
                )
                .tooltip("只查所选固定磁盘，跳过已标记的测试资料。需要检查测试目录时，请直接选择文件夹。")
                .on_click(cx.listener(|s, _, _, cx| s.confirm_deep(cx))),
            )
    }

    fn scan_status(&self, cx: &Context<Self>) -> Div {
        let mut block = ui::column().gap_1();
        if let Some(scan) = &self.scan {
            let scope = match &self.report.request {
                Some(GameSearchRequest::Common) => "常用位置".to_owned(),
                Some(GameSearchRequest::Disks { roots }) => roots
                    .iter()
                    .map(|p| p.display().to_string().trim_end_matches('\\').to_owned())
                    .collect::<Vec<_>>()
                    .join(" · "),
                Some(GameSearchRequest::Folder { root }) => root
                    .file_name()
                    .map(|v| v.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.display().to_string()),
                None => "本机版本".to_owned(),
            };
            let n = self.candidates.len();
            let message = match scan.state {
                VersionScanState::Scanning if self.cancelling => "正在停止查找…".into(),
                VersionScanState::Scanning => format!("正在查找 · 已找到 {n} 处"),
                VersionScanState::Completed if n == 0 => "没有找到新的游戏".into(),
                VersionScanState::Completed => format!("找到 {n} 处游戏或资料"),
                VersionScanState::Cancelled => format!("已停止查找 · 保留 {n} 处结果"),
                VersionScanState::Failed => "没有完成查找".into(),
            };
            let details = format!(
                "已查看 {} 个文件夹 · {} 个位置无法读取 · 跳过 {} 个链接或占位项 · 略过 {} 个系统、测试或其他排除目录",
                scan.directories_visited,
                self.report.unreadable,
                self.report.links_skipped,
                self.report.pruned
            );
            let mut row = ui::row()
                .w_full()
                .gap_3()
                .child(status(
                    "library-scan-status",
                    message,
                    scan.state == VersionScanState::Failed,
                    cx,
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(ui::note(scope, cx).truncate()),
                )
                .child(
                    Button::new("scan-coverage")
                        .ghost()
                        .h(px(31.))
                        .aria_expanded(self.coverage_open)
                        .icon(ui::icon(IconName::Info).text_color(cx.theme().muted_foreground))
                        .label(if self.report.unreadable > 0 {
                            "部分位置未读"
                        } else {
                            "查找详情"
                        })
                        .tooltip(details.clone())
                        .accessibility_label(details.clone())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.coverage_open = !s.coverage_open;
                            cx.notify()
                        })),
                );
            if self.scan_id.is_some() {
                row = row.child(self.stop_scan(cx));
            } else if n > 0 && self.tools.open() {
                row = row.child(
                    Button::new("change-search-scope")
                        .outline()
                        .label(if self.change_scope {
                            "收起范围"
                        } else {
                            "更换范围"
                        })
                        .aria_expanded(self.change_scope)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.change_scope = !s.change_scope;
                            cx.notify()
                        })),
                )
            }
            block = block.child(row);
            if self.coverage_open {
                block=block.child(ui::column().gap_1().p_3().rounded(px(10.)).bg(cx.theme().secondary)
                    .child(ui::note(details,cx))
                    .when(self.report.unreadable>0,|d|d.child(ui::note(
                        "系统保护、权限不足或路径变化都可能让部分位置无法读取。已经找到的结果仍可使用。",cx)))
                    .child(ui::note("只列出尚未添加的线索。跳过链接和标记的测试目录，选择具体文件夹可单独检查。",cx)));
            }
            if let Some(error) = &scan.error {
                block = block.child(status("library-scan-error", error.clone(), true, cx));
            }
        } else if self.scan_id.is_some() {
            block = block.child(
                ui::row()
                    .justify_between()
                    .child(status(
                        "library-scan-status",
                        "正在准备查找…".into(),
                        false,
                        cx,
                    ))
                    .child(self.stop_scan(cx)),
            );
        } else {
            block = block.child(
                ui::row()
                    .gap_4()
                    .rounded(px(14.))
                    .px_5()
                    .py_3()
                    .bg(linear_gradient(
                        95.,
                        linear_color_stop(cx.theme().primary.opacity(0.13), 0.),
                        linear_color_stop(cx.theme().secondary, 1.),
                    ))
                    .child(
                        img(crate::art::island(2))
                            .size(px(102.))
                            .object_fit(ObjectFit::Contain)
                            .flex_shrink_0(),
                    )
                    .child(
                        ui::column()
                            .gap_2()
                            .flex_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("把电脑上已有的游戏找回来"),
                            )
                            .child(div().text_sm().child(
                                "知道位置时，直接把游戏文件夹拖进窗口。也可以从下面选一个范围。",
                            ))
                            .child(ui::note("查找不会移动文件，选好以后再添加到游戏库。", cx)),
                    ),
            );
        }
        block
    }

    fn add_directory(&self, cx: &Context<Self>) -> Button {
        Button::new("add-library-root")
            .ghost()
            .label("直接添加目录…")
            .icon(ui::icon(IconName::FolderInput))
            .tooltip("已知游戏目录时，选择包含 versions 的文件夹即可添加。后续管理沿用原文件。")
            .disabled(self.busy)
            .on_click(cx.listener(|s, _, _, cx| s.pick_root(false, cx)))
    }
    fn stop_scan(&self, cx: &Context<Self>) -> Button {
        Button::new("cancel-library-scan")
            .outline()
            .label(if self.cancelling {
                "正在停止…"
            } else {
                "停止查找"
            })
            .icon(ui::icon(IconName::Square))
            .disabled(self.busy || self.cancelling)
            .on_click(cx.listener(|s, _, _, cx| s.cancel(cx)))
    }
}

impl Render for Discovery {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mute = cx.theme().muted_foreground;
        let blocking = self.error.iter().chain(self.pool_error.iter());
        let issues = self
            .snapshot
            .iter()
            .flat_map(|p| &p.issues)
            .chain(self.scan.iter().flat_map(|s| &s.issues));
        let mut seen = HashSet::new();
        let issues: Vec<_> = issues
            .filter(|i| seen.insert((&i.path, &i.message)))
            .collect();
        // A launcher sharing an already connected directory may have
        // installed another release there. Refreshing the library will show
        // it without adding it behind the player's back.
        let pending = self
            .pools()
            .filter(|p| p.pool.kind == VersionPoolKind::Discovered)
            .filter(|p| self.selected == ALL || self.selected == p.pool.pool_id)
            .find_map(|p| {
                let count = p
                    .versions
                    .iter()
                    .filter(|v| v.instance_id.is_none() && v.json_valid)
                    .count();
                (count > 0).then(|| {
                    (
                        p.pool.root.clone(),
                        super::results::root_label(&p.pool.root, &p.pool.name),
                        count,
                    )
                })
            });
        let selected_path = self
            .active_pool()
            .map(|p| p.pool.root.display().to_string());
        let open = self.tools.open();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!open,|d|d.child(ui::row().flex_wrap()
                .child(div().w(px(238.)).max_w_full().child(picker::Field::new(&self.source)
                    .accessibility_label("版本库来源").search_placeholder("搜索名称或目录")))
                .child(Button::new("library-scan-tools").outline().aria_expanded(false)
                    .accessibility_label("找回已有游戏").tooltip("查找本机和其他启动器的 Minecraft，不会自动接入。")
                    .child(ui::row().child(ui::icon(IconName::FolderSearch)).child("找回游戏")
                        .when(!self.candidates.is_empty(),|r|r.child(ui::tag(self.candidates.len().to_string(),cx.theme().primary)))
                        .child(self.tools.arrow(w,cx)))
                    .on_click(cx.listener(|s,_,_,cx|s.show_search(cx))))
                .child(self.add_directory(cx)))
                .children(selected_path.map(|path|ui::note(path,cx).truncate()))
                .children(pending.map(|(root,label,count)|{
                    ui::row().justify_between()
                        .child(ui::note(format!("「{label}」中有 {count} 个版本尚未登记"),cx).truncate())
                        .child(Button::new("recheck-connected-root").outline().label("重新核对目录")
                            .tooltip(format!("重新检查版本并接入新增内容。\n{}",root.display()))
                            .disabled(self.busy||self.loading)
                            .on_click(cx.listener(move|s,_,_,cx|s.add(root.clone(),None,cx))))
                }))
                .when(self.scan_id.is_some(),|d|d.child(self.scan_status(cx))))
            .when(open,|d|d.child(ui::column().gap_3()
                .child(ui::row().w_full().gap_3()
                    .child(Button::new("library-scan-tools").ghost().aria_expanded(true)
                        .icon(ui::icon(IconName::ArrowLeft)).label("游戏库")
                        .tooltip("返回游戏库。没查完的部分会在后台继续。")
                        .on_click(cx.listener(|s,_,_,cx|{s.tools.toggle(cx.reduce_motion());cx.emit(Changed::Filter);cx.notify();})))
                    .child(ui::heading("找回游戏"))
                    .child(ui::explain("game-discovery","查找和添加",
                        "查找不会自动添加。可以直接拖入游戏文件夹，或从选中的位置查找。",
                        "添加到游戏库会沿用原目录。Prism 和 MultiMC 可以先预览，再复制到新位置。",cx))
                    .child(div().flex_1())
                    .child(self.add_directory(cx))
                    .child(Button::new("edit-library-exclusions").ghost().label("排除目录")
                        .tooltip("跳过指定目录，隐藏其中已添加的游戏。不会删除文件，可以撤销。")
                        .disabled(self.scan_id.is_some()||self.busy||self.loading||self.snapshot.is_none())
                        .on_click(cx.listener(|s,_,w,cx|s.open_exclusions(w,cx)))))
                .child(self.scan_status(cx))
                .when(self.scan_id.is_none()&&(self.candidates.is_empty()||self.change_scope), |d|d.child(self.scan_tools(cx)))
                .when(!self.candidates.is_empty(),|d|d.child(ui::panel(cx).p_4().child(self.candidate_list(w,cx))))))
            .children(
                self.notice
                    .as_ref()
                    .map(|n| status("library-directory-notice", n.clone(), false, cx)),
            )
            .children(blocking.enumerate().map(|(i, e)| {
                status(
                    if i == 0 {
                        "library-directory-error"
                    } else {
                        "library-pool-error"
                    },
                    e.clone(),
                    true,
                    cx,
                )
            }))
            .when(self.pool_error.is_some(), |d| {
                d.child(
                    div().child(
                        Button::new("retry-library-pools")
                            .outline()
                            .label("重新读取目录")
                            .disabled(self.loading)
                            .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                    ),
                )
            })
            .when(!issues.is_empty(), |d| {
                let shown = self.issues.open();
                d.child(
                    self.issues
                        .button("library-pool-issues", "部分位置未能读取", w, cx)
                        .aria_expanded(shown)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.issues.toggle(cx.reduce_motion());
                            cx.notify();
                        })),
                )
                .when(shown, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(issues.into_iter().map(|issue| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_sm().child(issue.path.display().to_string()))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(mute)
                                            .child(issue.message.clone()),
                                    )
                            })),
                    )
                })
            })
    }
}
