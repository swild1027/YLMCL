use super::rows::Record;
use crate::{
    Desktop,
    player::{Row, state_label, subtitle},
    preferences::Preferences,
    ui,
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, WindowExt,
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
    },
    prelude::FluentBuilder as _,
    *,
};
use ylmcl_contract::{LocalVersionEntry, VersionCategory, VersionIssue, VersionIssueCode};

fn glyph(name: IconName) -> Icon {
    Icon::from(name).size(px(16.))
}

fn issue_label(code: VersionIssueCode) -> &'static str {
    match code {
        VersionIssueCode::UnreadableVersionJson => "版本文件无法读取",
        VersionIssueCode::InvalidVersionJson => "版本文件格式无效",
        VersionIssueCode::IdMismatch => "版本编号与目录不一致",
        VersionIssueCode::MissingParent => "缺少父版本",
        VersionIssueCode::MissingClientJar => "缺少客户端文件",
        VersionIssueCode::UnsupportedLoader => "暂不支持此加载器",
        VersionIssueCode::RegistrationFailed => "实例未能登记",
    }
}

pub(super) fn unregistered(entry: &LocalVersionEntry, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .w_full()
        .border_b_1()
        .border_color(t.border)
        .py_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(entry.display_name.clone()),
        )
        .child(
            div()
                .text_sm()
                .text_color(t.muted_foreground)
                .child(entry.version_dir.display().to_string()),
        )
        .children(entry.issues.iter().map(|issue| {
            div()
                .text_sm()
                .text_color(t.muted_foreground)
                .child(format!("{}：{}", issue_label(issue.code), issue.message))
        }))
}

impl Desktop {
    pub(super) fn library_row(
        &self,
        row: &Row,
        located: f32,
        record: &Record,
        selected: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let dense = self.compact_rows();
        let game = &row.instance;
        let id = &game.id;
        let t = cx.theme();
        if let Some(removal) = &self.deleting
            && &removal.id == id
        {
            return div().w_full().pb(px(if dense { 4. } else { 9. })).child(
                ui::row()
                    .w_full()
                    .h(px(if dense { 57. } else { 83. }))
                    .rounded(px(10.))
                    .bg(t.secondary)
                    .child(removal.view.clone()),
            );
        }
        let busy = self.home_selection.is_reading() || self.game_launch.active();
        let playing = self.game_launch.game() == Some(id);
        let browse_only = !playing
            && !self.home_selection.is_reading()
            && self.game_launch.stage() == Some(ylmcl_contract::LaunchStage::WindowReady);
        let broken = row.category() == VersionCategory::Broken;
        let unsupported = record
            .issues
            .iter()
            .any(|i| i.code == VersionIssueCode::UnsupportedLoader);
        let can_play = game.installed && record.can_launch();
        let installing = self.badge.installation(id);
        let action = if let Some((_, detail)) = &installing {
            *detail
        } else if can_play {
            "启动游戏"
        } else if game.installed {
            "修复游戏"
        } else {
            "安装游戏"
        };
        let title = row.display_name();
        let manage = id.clone();
        let mark: Hsla = if t.background.l > 0.5 {
            rgb(0x176da5)
        } else {
            rgb(0x86d6ff)
        }
        .into();
        let edge = if selected {
            t.primary.opacity(0.43)
        } else {
            t.border.opacity(0.57)
        };
        let fill = if selected { t.accent } else { t.secondary };
        let hover_edge = t.primary.opacity(0.60);
        let (edge, fill, hover_edge) = if located > 0. {
            (
                edge.blend(mark.opacity(0.92 * located)),
                fill.blend(mark.opacity(0.11 * located)),
                hover_edge.blend(mark.opacity(located)),
            )
        } else {
            (edge, fill, hover_edge)
        };
        let hover_fill = ui::row_hover(fill, cx);
        let mut line = div()
            .id(format!("library-row:{id}"))
            .test_support()
            .track_focus(&record.root_focus)
            .w_full()
            .min_h(px(if dense { 57. } else { 83. }))
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .py(px(if dense { 2. } else { 5. }))
            .pr(px(12.))
            .rounded(px(if dense { 8. } else { 13. }))
            .border_1()
            .border_color(edge)
            .bg(fill)
            .hover(move |d| d.bg(hover_fill).border_color(hover_edge))
            .when(located > 0., |d| {
                d.relative().child(
                    div()
                        .absolute()
                        .left_0()
                        .w(px(3.))
                        .h(px(if dense { 24. } else { 35. }))
                        .rounded_full()
                        .bg(mark.opacity(located))
                        .id(format!("located-game:{id}"))
                        .test_support()
                        .role(Role::Status)
                        .aria_label(format!("已定位到 {title}")),
                )
            })
            .child(ui::inset_row_body(
                &record.open_focus,
                Button::new(SharedString::from(format!("choose-{id}")))
                    .min_w_0()
                    .flex_1()
                    .min_h(px(if dense { 49. } else { 68. }))
                    .tooltip(format!(
                        "管理 {}\n{}",
                        title,
                        crate::java::path_text(&game.game_dir)
                    ))
                    .p_0()
                    .disabled((busy && !browse_only) || broken)
                    .accessibility_label(if row.favorite {
                        format!("{title} · 已收藏")
                    } else {
                        title.clone()
                    })
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px(px(14.))
                            .child(
                                img(row.artwork())
                                    .load_on_paint()
                                    .size(px(if dense { 39. } else { 57. }))
                                    .object_fit(ObjectFit::Contain)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .items_start()
                                    .gap_1()
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(if dense { 15. } else { 17. }))
                                                    .text_color(t.foreground)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(title.clone()),
                                            )
                                            .when(row.favorite, |d| {
                                                d.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_color(t.primary)
                                                        .child(glyph(IconName::Heart)),
                                                )
                                            })
                                            .when(selected, |d| {
                                                d.child(ui::tag("当前选择", t.primary))
                                            })
                                            .when(broken, |d| {
                                                d.child(ui::tag("需要处理", t.danger))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_sm()
                                            .text_color(t.muted_foreground)
                                            .child(format!(
                                                "{} · {}",
                                                subtitle(game),
                                                if broken {
                                                    "异常版本"
                                                } else {
                                                    state_label(game)
                                                }
                                            )),
                                    )
                                    .children(row.description.iter().map(|description| {
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_xs()
                                            .text_color(t.muted_foreground)
                                            .child(description.clone())
                                    }))
                                    .children(record.location.iter().map(|path| {
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_xs()
                                            .text_color(t.muted_foreground)
                                            .child(crate::java::path_text(path))
                                    })),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.manage(&manage, false, w, cx))),
            ));
        let mut actions = div().flex().items_center().gap_1().flex_shrink_0();
        if let Some(status) = self.launch_status(id, false, cx) {
            actions = actions.child(status);
        } else if !broken && !unsupported {
            let target = id.clone();
            actions = actions.child(
                Button::new(SharedString::from(format!("library-play:{id}")))
                    .outline()
                    .h(px(36.))
                    .min_w(px(112.))
                    .when(can_play && selected, |b| {
                        b.primary().bg(t.primary).text_color(t.primary_foreground)
                    })
                    .label(action)
                    .accessibility_label(format!("{action} {title}"))
                    .icon(glyph(if can_play && installing.is_none() {
                        IconName::Play
                    } else {
                        IconName::Download
                    }))
                    .disabled(busy || self.starting_install)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some((job, _)) = &installing {
                            s.browse_focus = w.focused(cx);
                            s.open_transfers(Some(job.clone()), cx)
                        } else if can_play {
                            s.launch(target.clone(), cx.global::<Preferences>().launch_window, w);
                            cx.notify();
                        } else {
                            s.install_existing(target.clone(), cx);
                        }
                    })),
            );
        }
        if !record.issues.is_empty() {
            let issues = record.issues.clone();
            let path = record
                .location
                .clone()
                .unwrap_or_else(|| game.game_dir.clone());
            let title = title.clone();
            actions = actions.child(
                Button::new(SharedString::from(format!("library-issues:{id}")))
                    .ghost()
                    .label("查看原因")
                    .accessibility_label(format!("查看 {title} 的版本问题"))
                    .on_click(move |_, w, cx| show_issues(&title, &path, &issues, w, cx)),
            );
        }
        let owner = cx.weak_entity();
        let menu_id = id.clone();
        let menu_title = title.clone();
        actions = actions.child(
            Button::new(SharedString::from(format!("library-more:{id}")))
                .ghost()
                .icon(ui::icon(IconName::Ellipsis))
                .tooltip("世界存档、游戏设置和删除")
                .accessibility_label(format!("{title} 的实例操作"))
                .disabled(busy)
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, _| {
                    let settings = owner.clone();
                    let target = menu_id.clone();
                    let remove = owner.clone();
                    let remove_id = menu_id.clone();
                    let title = menu_title.clone();
                    let saves = owner.clone();
                    let game = menu_id.clone();
                    menu.item(
                        PopupMenuItem::new("世界存档与备份").on_click(move |_, w, cx| {
                            let saves = saves.clone();
                            let game = game.clone();
                            w.defer(cx, move |w, cx| {
                                let _ = saves.update(cx, |s, cx| s.manage_saves(&game, w, cx));
                            });
                        }),
                    )
                    .item(PopupMenuItem::new("游戏设置").on_click(move |_, w, cx| {
                        let settings = settings.clone();
                        let id = target.clone();
                        w.defer(cx, move |w, cx| {
                            let _ =
                                settings.update(cx, |s, cx| s.open_instance_settings(&id, w, cx));
                        })
                    }))
                    .separator()
                    .item(
                        PopupMenuItem::new("删除游戏…")
                            .danger()
                            .on_click(move |_, w, cx| {
                                let remove = remove.clone();
                                let id = remove_id.clone();
                                let title = title.clone();
                                w.defer(cx, move |w, cx| {
                                    let _ = remove.update(cx, |s, cx| {
                                        s.review_library_delete(id, title, w, cx)
                                    });
                                })
                            }),
                    )
                }),
        );
        line = line.child(actions);
        div()
            .w_full()
            .pb(px(if dense { 4. } else { 9. }))
            .child(line)
    }
}

fn show_issues(
    title: &str,
    path: &std::path::Path,
    issues: &[VersionIssue],
    w: &mut Window,
    cx: &mut App,
) {
    let title = format!("{title} · 版本问题");
    let path = path.display().to_string();
    let issues = issues.to_vec();
    let restore = w.focused(cx);
    w.open_dialog(cx, move |d, w, cx| {
        let muted = cx.theme().muted_foreground;
        let restore = restore.clone();
        d.centered()
            .w((w.viewport_size().width - px(36.)).min(px(550.)))
            .title(title.clone())
            .child(
                div()
                    .id("library-version-issues")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_sm().text_color(muted).child(path.clone()))
                    .children(issues.iter().map(|issue| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(issue_label(issue.code)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child(issue.message.clone()),
                            )
                    })),
            )
            .on_close(move |_, w, cx| {
                if let Some(f) = restore.clone() {
                    w.defer(cx, move |w, cx| f.focus(w, cx))
                }
            })
    });
}
