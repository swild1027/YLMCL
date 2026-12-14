use super::*;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
};
use std::ops::Range;
use ylmcl_contract::{VersionScanScope, VersionScanState};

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
        let running = self.scan_id.is_some();
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("scan-known-roots")
                    .outline()
                    .label("扫描已知目录")
                    .disabled(self.busy || running)
                    .on_click(cx.listener(|s, _, _, cx| s.start(false, cx))),
            )
            .child(
                Button::new("scan-fixed-disks")
                    .outline()
                    .label("深度扫描…")
                    .tooltip("选择这次要找的磁盘，确认后才会开始搜索。可中途停止。")
                    .disabled(self.busy || running)
                    .on_click(cx.listener(|s, _, w, cx| s.confirm_deep(w, cx))),
            )
            .child(
                Button::new("edit-library-exclusions")
                    .ghost()
                    .label("管理排除目录")
                    .disabled(self.busy || running || self.loading || self.snapshot.is_none())
                    .on_click(cx.listener(|s, _, w, cx| s.open_exclusions(w, cx))),
            )
    }

    fn scan_status(&self, cx: &Context<Self>) -> Div {
        let mut block = div().flex().flex_col().gap_1();
        if let Some(scan) = &self.scan {
            let title = match scan.state {
                VersionScanState::Scanning => "正在扫描",
                VersionScanState::Completed => "扫描完成",
                VersionScanState::Cancelled => "扫描已取消",
                VersionScanState::Failed => "扫描失败",
            };
            let scope = if scan.scope == VersionScanScope::FixedVolumes {
                "固定磁盘"
            } else {
                "已知目录"
            };
            block = block.child(status(
                "library-scan-status",
                format!(
                    "{title} · {scope} · 已查看 {} 个目录 · {} 个待确认",
                    scan.directories_visited,
                    self.candidates.len(),
                ),
                scan.state == VersionScanState::Failed,
                cx,
            ));
            if let Some(current) = &scan.current {
                block = block.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(current.clone()),
                );
            }
            if let Some(error) = &scan.error {
                block = block.child(status("library-scan-error", error.clone(), true, cx));
            }
        } else if self.scan_id.is_some() {
            block = block.child(status(
                "library-scan-status",
                "正在准备目录扫描…".into(),
                false,
                cx,
            ));
        }
        if self.scan_id.is_some() {
            block = block.child(
                div().child(
                    Button::new("cancel-library-scan")
                        .ghost()
                        .label(if self.cancelling {
                            "正在取消…"
                        } else {
                            "取消扫描"
                        })
                        .disabled(self.busy || self.cancelling)
                        .on_click(cx.listener(|s, _, _, cx| s.cancel(cx))),
                ),
            );
        }
        block
    }

    fn candidate_list(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement {
        let count = self.candidates.len();
        let theme = cx.theme();
        let rows = uniform_list(
            "library-candidates",
            count,
            cx.processor(|s, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| s.candidates.get(i))
                    .map(|path| {
                        let target = path.clone();
                        let label = path.display().to_string();
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .h(px(47.))
                            .min_w_0()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(label.clone()),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "accept-library-candidate:{label}"
                                )))
                                .outline()
                                .label("加入版本库")
                                .accessibility_label(format!("加入版本库：{label}"))
                                .disabled(s.busy)
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.add(target.clone(), cx)),
                                ),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.candidate_scroll)
        .h(px(
            (47. * count as f32).min((w.viewport_size().height.as_f32() * 0.29).max(141.))
        ));
        div()
            .id("library-candidates-panel")
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .p_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("待确认的目录 · {count}")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("扫描不会把备份或测试目录自动加入。确认是你要管理的游戏目录后再添加。"),
            )
            .child(rows)
    }
}

impl Render for Discovery {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rule = cx.theme().border;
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
        let selected_path = self
            .active_pool()
            .map(|p| p.pool.root.display().to_string());
        let open = self.tools.open();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(px(238.)).max_w_full().child(
                            picker::Field::new(&self.source)
                                .accessibility_label("版本库来源")
                                .search_placeholder("搜索名称或目录"),
                        ),
                    )
                    .child(
                        Button::new("add-library-root")
                            .outline()
                            .label("添加游戏目录…")
                            .tooltip(
                                "选择已有版本所在的目录。登记后就能在游戏库切换，不会搬走原文件。",
                            )
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.pick_root(cx))),
                    )
                    .child(
                        Button::new("library-scan-tools")
                            .ghost()
                            .aria_expanded(open)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child("目录与扫描")
                                    .child(self.tools.arrow(w, cx)),
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tools.toggle(cx.reduce_motion());
                                cx.notify();
                            })),
                    ),
            )
            .children(selected_path.map(|path| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(mute)
                    .child(path)
            }))
            .when(open, |d| {
                d.child(
                    div()
                        .border_t_1()
                        .border_color(rule)
                        .pt_2()
                        .child(self.scan_tools(cx))
                        .child(
                            crate::ui::note(
                                "先查找常见安装位置。找不到时，再选择其他磁盘进行深度扫描。",
                                cx,
                            )
                            .mt_2(),
                        ),
                )
            })
            .child(self.scan_status(cx))
            .when(!self.candidates.is_empty(), |d| {
                d.child(self.candidate_list(w, cx))
            })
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
