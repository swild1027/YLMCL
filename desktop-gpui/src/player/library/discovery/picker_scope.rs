use super::*;
use crate::ui;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
};

struct Drives {
    rows: Vec<(PathBuf, bool)>,
    owner: WeakEntity<Discovery>,
}

impl Discovery {
    pub(super) fn confirm_deep(&mut self, cx: &mut Context<Self>) {
        if self.scan_id.is_some() || self.busy {
            return;
        }
        self.run(
            cx,
            |service| Ok(service.game_search_disks()),
            |_, disks, w, cx| {
                let owner = cx.weak_entity();
                let restore = w.focused(cx);
                let panel = cx.new(|_| Drives {
                    owner,
                    rows: disks.into_iter().map(|dir| (dir, true)).collect(),
                });
                w.open_dialog(cx, move |dialog, w, _| {
                    let restore = restore.clone();
                    dialog
                        .centered()
                        .w((w.viewport_size().width - px(36.)).min(px(526.)))
                        .title("在哪些磁盘上找游戏？")
                        .child(panel.clone())
                        .on_close(move |_, w, cx| {
                            if let Some(f) = restore.clone() {
                                w.defer(cx, move |w, cx| f.focus(w, cx))
                            }
                        })
                });
            },
        );
    }
}

impl Render for Drives {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let count = self.rows.iter().filter(|r| r.1).count();
        let all = !self.rows.is_empty() && count == self.rows.len();
        let mut body = ui::column().gap_4();
        if self.rows.is_empty() {
            body = body.child(ui::note(
                "没有找到可用的本机固定磁盘。可以返回选择文件夹，包括移动硬盘里的游戏目录。",
                cx,
            ));
        } else {
            body = body
                .child(
                    ui::row()
                        .justify_between()
                        .child(
                            ui::row()
                                .child(ui::icon(IconName::HardDrive).text_color(t.primary))
                                .child(ui::note(format!("本机固定磁盘 · 已选 {count} 个"), cx)),
                        )
                        .child(
                            Button::new("library-drives-all")
                                .ghost()
                                .label(if all { "取消全选" } else { "全选" })
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    for (_, on) in &mut s.rows {
                                        *on = !all;
                                    }
                                    cx.notify()
                                })),
                        ),
                )
                .child(
                    ui::row()
                        .id("search-drive-grid")
                        .max_h(px(216.))
                        .overflow_y_scroll()
                        .flex_wrap()
                        .gap_2()
                        .children(self.rows.iter().enumerate().map(|(index, (root, on))| {
                            let label = root.display().to_string();
                            div()
                                .flex()
                                .items_center()
                                .w(px(106.))
                                .h(px(46.))
                                .px_3()
                                .rounded(px(10.))
                                .border_1()
                                .border_color(if *on {
                                    t.primary.opacity(0.48)
                                } else {
                                    t.border
                                })
                                .bg(if *on {
                                    t.primary.opacity(0.08)
                                } else {
                                    t.secondary
                                })
                                .child(
                                    Checkbox::new(("library-drive", index))
                                        .label(label)
                                        .checked(*on)
                                        .on_click(cx.listener(move |s, value, _, cx| {
                                            s.rows[index].1 = *value;
                                            cx.notify()
                                        })),
                                )
                        })),
                )
                .child(ui::note(
                    "先看所选盘里的常用位置，再继续查找其他文件夹。已排除的目录和链接会跳过。",
                    cx,
                ))
                .child(
                    ui::row()
                        .child(ui::icon(IconName::ShieldCheck).text_color(t.primary))
                        .child(
                            div()
                                .text_sm()
                                .child("只查找，不自动接入。可以边找边用，随时停止。"),
                        ),
                );
        }
        body.child(
            ui::row()
                .justify_end()
                .mt_1()
                .child(
                    Button::new("dismiss-deep-version-scan")
                        .ghost()
                        .label("取消")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("confirm-deep-version-scan")
                        .primary()
                        .icon(ui::icon(IconName::Search))
                        .label("开始查找")
                        .disabled(count == 0)
                        .on_click(cx.listener(|s, _, w, cx| {
                            let roots: Vec<_> =
                                s.rows.iter().filter(|r| r.1).map(|r| r.0.clone()).collect();
                            if roots.is_empty() {
                                return;
                            }
                            w.close_dialog(cx);
                            let _ = s.owner.update(cx, |s, cx| {
                                s.start(GameSearchRequest::Disks { roots }, cx)
                            });
                        })),
                ),
        )
    }
}
