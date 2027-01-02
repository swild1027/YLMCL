use super::*;
use crate::ui::status;
use gpui_kit::{
    assets::IconName,
    component::{Icon, switch::Switch},
};
use std::ops::Range;

const ROW_HEIGHT: f32 = 60.0;

fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn issue_text(raw: &str) -> &str {
    if raw.starts_with("metadata_unreadable:") {
        "模组信息格式不完整，部分信息可能只显示文件名"
    } else if raw.starts_with("unreadable_jar:") {
        "无法读取模组文件，请检查文件是否完整"
    } else if raw.starts_with("managed receipt ") {
        "安装记录还在，但对应文件已找不到"
    } else {
        raw
    }
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
impl ModDesk {
    fn impact_panel(&self, action: &Power, cx: &mut Context<Self>) -> Div {
        let affected = &action.impact;
        let first = &affected[0];
        let name = |file: &str| {
            self.listing
                .as_ref()
                .and_then(|i| i.listing.rows.iter().find(|row| row.file_name == file))
                .map(|r| r.metadata.name.clone())
                .unwrap_or_else(|| file.to_owned())
        };
        let text = format!(
            "「{}」需要「{}」。停用后，游戏可能无法启动。",
            name(&first.dependent),
            name(&first.provider)
        );
        let count = action.rows.len();
        crate::ui::panel(cx)
            .gap_2()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(crate::ui::icon(IconName::TriangleAlert))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if count == 1 {
                                "还有模组需要它"
                            } else {
                                "停用这些模组会影响其他模组"
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("mod-impact-details")
                            .ghost()
                            .label(format!("查看 {} 条依赖", affected.len()))
                            .on_click(cx.listener(|s, _, w, cx| {
                                let Some(action) = &s.confirm else { return };
                                let lines = action
                                    .impact
                                    .iter()
                                    .map(|a| ylmcl_contract::VersionPoolIssue {
                                        path: a.dependent.clone().into(),
                                        message: format!(
                                            "需要 {} 提供的 {}",
                                            a.provider, a.dependency
                                        ),
                                    })
                                    .collect();
                                Self::show_issues(lines, "停用后可能受影响的模组", w, cx)
                            })),
                    ),
            )
            .child(status("mod-impact", text, false, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("mod-impact-proceed")
                            .outline()
                            .label(format!("仍然停用 {count} 项"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(action) = s.confirm.take() {
                                    s.change(Change::Power(action), cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("mod-impact-cancel")
                            .primary()
                            .label("保持原样")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.confirm = None;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn feedback_bar(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = div().flex().items_center().gap_2().w_full().min_w_0();
        if let Some(error) = &self.error {
            bar = bar.child(div().flex_1().min_w_0().child(status(
                "mods-error",
                error.clone(),
                true,
                cx,
            )));
        } else if let Some(note) = &self.notice {
            bar = bar.child(div().flex_1().min_w_0().child(status(
                "mods-notice",
                note.clone(),
                false,
                cx,
            )));
        }
        if let Some((review, enabled)) = &self.feedback.undo {
            let label = if *enabled { "停用" } else { "启用" };
            bar = bar.child(
                Button::new("undo-mod-toggle")
                    .outline()
                    .icon(crate::ui::icon(IconName::RotateCcw))
                    .label(format!("撤销{label} · {}", review.row_ids().count()))
                    .disabled(self.blocked() || !self.writable())
                    .on_click(cx.listener(|s, _, _, cx| s.undo(cx))),
            );
        }
        if !self.feedback.failed.is_empty() {
            bar = bar.child(
                Button::new("mod-change-failures")
                    .outline()
                    .label("查看原因")
                    .on_click(cx.listener(|s, _, w, cx| {
                        Self::show_issues(s.feedback.failed.clone(), "未完成的模组", w, cx)
                    })),
            );
        }
        if let Some(i) = &self.listing
            && !i.listing.issues.is_empty()
        {
            bar = bar.child(
                Button::new("mod-read-issues")
                    .ghost()
                    .icon(crate::ui::icon(IconName::TriangleAlert))
                    .label(format!("{} 项需核对", i.listing.issues.len()))
                    .tooltip("查看受影响的文件和具体原因")
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(i) = &s.listing {
                            Self::show_issues(i.listing.issues.clone(), "需要核对的模组", w, cx)
                        }
                    })),
            );
        }
        bar
    }

    fn show_issues(
        lines: Vec<ylmcl_contract::VersionPoolIssue>,
        title: &'static str,
        w: &mut Window,
        cx: &mut App,
    ) {
        let lines = Arc::new(lines);
        w.open_dialog(cx, move |d, _, cx| {
            let lines = lines.clone();
            let n = lines.len();
            let color = cx.theme().muted_foreground;
            d.title(format!("{title} · {n} 项")).w(px(628.)).child(
                uniform_list("mod-issues-list", n, move |range, _, _| {
                    range
                        .map(|i| {
                            let issue = &lines[i];
                            let name = issue
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let detail = format!("{}\n{}", issue.path.display(), issue.message);
                            div()
                                .id(("mod-issue", i))
                                .test_support()
                                .role(Role::Group)
                                .aria_label(format!("{name} · {}", issue_text(&issue.message)))
                                .w_full()
                                .h(px(67.))
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .text_color(color)
                                        .child(issue_text(&issue.message).to_string()),
                                )
                                .tooltip(move |w, cx| {
                                    component::tooltip::Tooltip::new(detail.clone()).build(w, cx)
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h(px(67. * n.min(5) as f32)),
            )
        });
    }
    fn filter_strip(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .children(FILTERS.into_iter().enumerate().map(|(i, filter)| {
                let count = if self.listing.is_none()
                    || filter == Filter::Updates && self.updates.is_none()
                {
                    "—".into()
                } else {
                    self.filtered_counts[i].to_string()
                };
                Button::new(filter.id())
                    .ghost()
                    .label(format!("{} · {count}", filter.label()))
                    .selected(self.filter == filter)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.filter != filter {
                            s.filter = filter;
                            s.index(true, cx);
                            cx.notify();
                        }
                    }))
            }))
            .child(div().flex_1())
            .child(self.bulk(cx))
            .child(
                Button::new("check-mod-updates")
                    .outline()
                    .label("检查更新")
                    .disabled(
                        self.blocked()
                            || !self.updates_allowed()
                            || self
                                .listing
                                .as_ref()
                                .is_none_or(|v| v.listing.rows.is_empty()),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.check_updates(cx))),
            )
    }
    fn bulk(&self, cx: &mut Context<Self>) -> Div {
        if !self.writable() {
            return div();
        }
        let [off, on] = self.selected_counts;
        let visible = off + on;
        let hidden = self.selected.len() - visible;
        let all = visible != 0 && visible == self.visible_rows.len();
        let blocked = self.blocked();
        let mut pane = div().flex().flex_wrap().gap_2().items_center().child(
            Checkbox::new("select-visible-mods")
                .checked(all)
                .indeterminate(!all && visible > 0)
                .label(if visible == 0 {
                    "全选筛选结果".into()
                } else {
                    format!("已选 {visible} 项")
                })
                .disabled(blocked || self.visible_rows.is_empty())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(i) = &s.listing {
                        for &ix in &s.visible_rows {
                            let id = &i.listing.rows[ix].row_id;
                            if all {
                                s.selected.remove(id);
                            } else {
                                s.selected.insert(id.clone());
                            }
                        }
                        s.count_selected();
                        cx.notify();
                    }
                })),
        );
        if hidden > 0 {
            pane = pane.child(
                Button::new("clear-hidden-mods")
                    .ghost()
                    .label(format!("取消勾选隐藏的 {hidden} 项"))
                    .tooltip("批量启停只影响当前筛选结果，隐藏项会保持原样")
                    .accessibility_label(format!("取消勾选筛选外的 {hidden} 项"))
                    .disabled(blocked)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.selected = s
                            .visible_snapshot()
                            .filter(|row| s.selected.contains(&row.row_id))
                            .map(|row| row.row_id.clone())
                            .collect();
                        cx.notify();
                    })),
            );
        }
        if visible > 0 {
            for (id, label, enable, count) in [
                ("enable-selected-mods", "启用", true, off),
                ("disable-selected-mods", "停用", false, on),
            ] {
                if count == 0 {
                    continue;
                }
                pane = pane.child(
                    Button::new(id)
                        .outline()
                        .label(format!("{label} {count} 项"))
                        .tooltip(format!("只{label}当前筛选中需要改变的 {count} 项"))
                        .disabled(blocked)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let rows: Vec<_> = s
                                .visible_snapshot()
                                .filter(|r| r.enabled != enable && s.selected.contains(&r.row_id))
                                .map(|r| (r.row_id.clone(), r.file_name.clone()))
                                .collect();
                            if !rows.is_empty() {
                                s.change(Change::Power(Power::new(rows, enable)), cx);
                            }
                        })),
                );
            }
        }
        pane
    }
    fn artwork(&self, r: &LocalModRow, cx: &mut Context<Self>) -> Div {
        let artwork = self.art.read(cx);
        let raster = r
            .metadata
            .icon_digest
            .as_deref()
            .and_then(Gallery::raster_key);
        let icon = artwork
            .loaded(r.project_icon_url.as_deref())
            .or_else(|| artwork.loaded(raster.as_deref()));
        let remote = r
            .project_icon_url
            .as_ref()
            .filter(|id| !artwork.knows(id))
            .cloned();
        let local = r
            .metadata
            .icon_digest
            .as_ref()
            .zip(raster.as_ref())
            .filter(|(_, key)| !artwork.knows(key))
            .map(|(digest, _)| digest.clone());
        if remote.is_some() || local.is_some() {
            let gallery = self.art.clone();
            let data = self.data.clone();
            cx.defer(move |cx| {
                gallery.update(cx, |gallery, cx| {
                    if let Some(digest) = local {
                        gallery.want_raster(&data, &digest, cx);
                    }
                    gallery.want(remote.as_deref(), cx);
                })
            });
        }
        let tile = div()
            .size(px(36.))
            .rounded(cx.theme().radius)
            .bg(cx.theme().secondary)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center();
        match icon {
            Some(icon) => tile.child(img(icon).size_full().object_fit(ObjectFit::Contain)),
            None => tile.child(
                Icon::new(IconName::Box)
                    .size(px(19.))
                    .text_color(cx.theme().muted_foreground),
            ),
        }
    }
    fn mod_row(&self, row: &LocalModRow, cx: &mut Context<Self>) -> Div {
        let update = self
            .updates
            .as_ref()
            .and_then(|checks| checks.get(&row.row_id));
        let id = &row.row_id;
        let picked = self.selected.contains(id);
        let enabled = row.enabled;
        let file_first = cx
            .global::<crate::preferences::Preferences>()
            .mod_file_first;
        let (title, subtitle) = if file_first {
            (&row.file_name, &row.metadata.name)
        } else {
            (&row.metadata.name, &row.file_name)
        };
        let title = title.clone();
        let version = row.metadata.version.as_deref().unwrap_or("");
        let mut main = div()
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .min_w_0()
            .border_b_1()
            .border_color(cx.theme().border)
            .hover(|s| s.bg(cx.theme().muted.opacity(0.48)))
            .when(picked, |d| d.bg(cx.theme().primary.opacity(0.075)))
            .child(
                Checkbox::new(SharedString::from(format!("select-mod:{id}")))
                    .aria_label(format!("选择 {}", row.metadata.name))
                    .checked(picked)
                    .disabled(self.blocked() || !self.writable())
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |s, v, _, cx| {
                            if *v {
                                s.selected.insert(id.clone());
                            } else {
                                s.selected.remove(&id);
                            }
                            s.count_selected();
                            cx.notify();
                        }
                    })),
            )
            .child(self.artwork(row, cx))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.clone()),
                            )
                            .when(!version.is_empty(), |d| {
                                d.child(muted(version.to_owned(), cx).truncate())
                            }),
                    )
                    .child(
                        muted(
                            if subtitle == &title {
                                row.metadata.description.clone().unwrap_or_default()
                            } else {
                                subtitle.clone()
                            },
                            cx,
                        )
                        .truncate(),
                    ),
            );
        if update.is_some_and(|u| u.state == ModUpdateState::UpdateAvailable) {
            let record = row.clone();
            let proposal = update.cloned().expect("shown candidate");
            main = main.child(
                Button::new(SharedString::from(format!("review-mod:{id}")))
                    .ghost()
                    .label("可更新")
                    .accessibility_label(format!("查看 {} 的兼容更新", row.metadata.name))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.review_update(record.clone(), proposal.clone(), w, cx)
                    })),
            );
        }
        main.child(
            div()
                .flex_shrink_0()
                .text_sm()
                .text_color(if enabled {
                    cx.theme().primary
                } else {
                    cx.theme().muted_foreground
                })
                .child(if enabled { "已启用" } else { "已停用" }),
        )
        .child(
            Switch::new(SharedString::from(format!("mod-{id}")))
                .checked(enabled)
                .tooltip(if enabled {
                    "停用这个模组"
                } else {
                    "启用这个模组"
                })
                .accessibility_label(format!(
                    "{} {}",
                    if enabled { "停用" } else { "启用" },
                    row.metadata.name
                ))
                .disabled(self.blocked() || !self.writable())
                .on_click(cx.listener({
                    let entry = (id.clone(), row.file_name.clone());
                    move |s, checked: &bool, _, cx| {
                        s.change(Change::Power(Power::new(vec![entry.clone()], *checked)), cx)
                    }
                })),
        )
        .child(
            Button::new(SharedString::from(format!("details-mod:{id}")))
                .ghost()
                .label("详情")
                .disabled(self.blocked())
                .accessibility_label(format!("查看 {} 的详情", row.metadata.name))
                .on_click(cx.listener({
                    let row = row.clone();
                    let update = update.cloned();
                    move |s, _, w, cx| s.details(row.clone(), update.clone(), w, cx)
                })),
        )
    }

    fn details(
        &mut self,
        row: LocalModRow,
        update: Option<ModUpdateRow>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let delete = self.writable() && !self.blocked();
        let updates = update.is_some();
        w.open_dialog(cx, move |d, _, cx| {
            let mut detail = div()
                .id("mod-detail-scroll")
                .max_h(rems(25.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_3()
                .child(muted(row.disk_path.display().to_string(), cx))
                .child(muted(
                    format!(
                        "{} · {} · {}",
                        if row.enabled {
                            "已启用"
                        } else {
                            "已停用"
                        },
                        crate::transfers::bytes(row.size_bytes),
                        if row.managed {
                            "来源已记录"
                        } else {
                            "来源未确认"
                        }
                    ),
                    cx,
                ))
                .children(
                    row.metadata
                        .version
                        .clone()
                        .map(|v| muted(format!("版本：{v}"), cx)),
                )
                .children(row.metadata.description.clone())
                .when(!row.metadata.authors.is_empty(), |d| {
                    d.child(muted(
                        format!("作者：{}", row.metadata.authors.join("、")),
                        cx,
                    ))
                })
                .when(
                    !row.metadata.contained_mods.is_empty() || !row.metadata.mod_ids.is_empty(),
                    |d| {
                        d.child(muted(
                            format!(
                                "包含的 Mod：{}",
                                if row.metadata.contained_mods.is_empty() {
                                    row.metadata.mod_ids.join("、")
                                } else {
                                    row.metadata.contained_mods.join("、")
                                }
                            ),
                            cx,
                        ))
                    },
                )
                .children(row.issues.iter().map(|e| {
                    let detail = e.message.clone();
                    let label = match e.code {
                        ylmcl_contract::ModIssueCode::MetadataUnreadable => {
                            "无法完整读取模组介绍。文件名仍可用于识别。"
                        }
                        ylmcl_contract::ModIssueCode::UnreadableJar => {
                            "无法读取模组内容，请检查文件是否完整。"
                        }
                        ylmcl_contract::ModIssueCode::ReceiptFileMissing => {
                            "找不到安装记录中的文件。"
                        }
                    };
                    div()
                        .id(SharedString::from(format!("mod-issue-{}", e.code.as_str())))
                        .child(muted(label, cx))
                        .tooltip(move |w, cx| {
                            component::tooltip::Tooltip::new(detail.clone()).build(w, cx)
                        })
                }));
            if let Some(update) = &update {
                detail = detail
                    .child(muted(update_label(update.state), cx))
                    .children(update.message.clone().map(|msg| muted(msg, cx)));
            }
            let locate = row.row_id.clone();
            let remove = row.clone();
            let scan = update.clone();
            let row_for_review = row.clone();
            let locate_owner = owner.clone();
            let remove_owner = owner.clone();
            let update_owner = owner.clone();
            d.centered()
                .title(row.metadata.name.clone())
                .w(px(600.))
                .child(detail)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .pt_3()
                        .child(
                            Button::new("reveal-local-mod")
                                .outline()
                                .label("定位文件")
                                .on_click(move |_, _, cx| {
                                    let _ = locate_owner
                                        .update(cx, |s, cx| s.folder(Some(locate.clone()), cx));
                                }),
                        )
                        .when(
                            updates && update.as_ref().is_some_and(|x| x.candidate.is_some()),
                            |d| {
                                d.child(
                                    Button::new("review-update-from-details")
                                        .outline()
                                        .label("查看兼容更新")
                                        .on_click(move |_, w, cx| {
                                            let row = row_for_review.clone();
                                            let scan =
                                                scan.clone().expect("review shown with an update");
                                            let panel = update_owner.clone();
                                            w.close_dialog(cx);
                                            w.defer(cx, move |w, cx| {
                                                let _ = panel.update(cx, |s, cx| {
                                                    s.review_update(row, scan, w, cx)
                                                });
                                            });
                                        }),
                                )
                            },
                        )
                        .child(
                            Button::new("ask-remove-mod")
                                .danger()
                                .label("删除 Mod")
                                .disabled(!delete)
                                .on_click(move |_, w, cx| {
                                    let record = remove.clone();
                                    let panel = remove_owner.clone();
                                    w.close_dialog(cx);
                                    w.defer(cx, move |w, cx| {
                                        let _ = panel
                                            .update(cx, |s, cx| s.confirm_remove(record, w, cx));
                                    });
                                }),
                        ),
                )
        });
    }
    fn confirm_remove(&mut self, row: LocalModRow, w: &mut Window, cx: &mut Context<Self>) {
        if self.blocked() || !self.writable() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let service = self.service.clone();
        let review = self.review();
        let row_id = row.row_id.clone();
        let window = w.window_handle();
        let preview = self
            .files
            .run(move || service.reviewed_mod_remove_preview(&review, &row_id));
        cx.spawn(async move |owner, cx| {
            let preview = preview.await.and_then(|r| r.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |desk, cx| {
                    desk.busy = false;
                    cx.notify();
                    let target = match preview {
                        Ok(p) if p.disk_path == row.disk_path => p,
                        Ok(_) => {
                            desk.error = Some("Mod 位置已改变，请刷新后重新检查。".into());
                            return;
                        }
                        Err(message) => {
                            desk.error = Some(message);
                            return;
                        }
                    };
                    if !desk.writable() || w.has_active_dialog(cx) {
                        return;
                    }
                    let name = target
                        .disk_path
                        .file_name()
                        .expect("Mod file name")
                        .to_string_lossy()
                        .into_owned();
                    let owner = cx.weak_entity();
                    w.open_dialog(cx, move |d, w, cx| {
                        let owner = owner.clone();
                        let name = name.clone();
                        let row_id = row.row_id.clone();
                        let confirmation = target.confirmation.clone();
                        d.centered()
                            .w((w.viewport_size().width - px(36.)).min(px(460.)))
                            .title("删除 Mod 文件？")
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(
                                        div().font_weight(FontWeight::SEMIBOLD).child(name.clone()),
                                    )
                                    .child(muted(
                                        "文件将从当前实例删除。若只是暂时不使用，可以选择停用。",
                                        cx,
                                    ))
                                    .children(target.dependency_warnings.first().map(|first| {
                                        div().text_sm().child(format!(
                                            "依赖提示（共 {} 条）　{first}",
                                            target.dependency_warnings.len()
                                        ))
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_end()
                                            .gap_2()
                                            .child(
                                                Button::new("cancel-mod-removal")
                                                    .outline()
                                                    .label("取消")
                                                    .on_click(|_, w, cx| w.close_dialog(cx)),
                                            )
                                            .child(
                                                Button::new("confirm-mod-removal")
                                                    .danger()
                                                    .label("删除文件")
                                                    .on_click(move |_, w, cx| {
                                                        w.close_dialog(cx);
                                                        let (owner, row_id, name, confirmation) = (
                                                            owner.clone(),
                                                            row_id.clone(),
                                                            name.clone(),
                                                            confirmation.clone(),
                                                        );
                                                        w.defer(cx, move |_, cx| {
                                                            let _ = owner.update(cx, |s, cx| {
                                                                s.change(
                                                                    Change::Remove {
                                                                        row_id,
                                                                        name,
                                                                        confirmation,
                                                                    },
                                                                    cx,
                                                                )
                                                            });
                                                        });
                                                    }),
                                            ),
                                    ),
                            )
                    });
                });
            });
        })
        .detach();
    }
    fn review_update(
        &mut self,
        row: LocalModRow,
        update: ModUpdateRow,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(candidate) = &update.candidate else {
            return;
        };
        let verified = update_request(&self.id, &row, &update);
        let allowed =
            verified.is_some() && self.writable() && self.updates_allowed() && !self.blocked();
        let title = format!("兼容更新 · {}", row.metadata.name);
        let old = format!(
            "当前：{} · {}",
            row.metadata.version.as_deref().unwrap_or("版本未知"),
            row.file_name
        );
        let next = format!(
            "候选：{} · {}",
            candidate.version_number, candidate.file_name
        );
        let source = match update.source_id.as_deref() {
            Some("modrinth-v2") => "Modrinth",
            Some("curseforge-v1") => "CurseForge",
            _ => "来源未知",
        };
        let digest = verified
            .as_ref()
            .map(|req| format!("{source} · SHA-1 {}", req.expected_sha1))
            .unwrap_or_else(|| "候选没有匹配的发行版身份或 SHA-1，不能提交。".into());
        let owner = cx.weak_entity();
        if !allowed {
            let reason = if !self.writable() {
                "共享目录只读。"
            } else if !self.updates_allowed() {
                "当前实例尚未允许 Mod 更新。"
            } else if self.blocked() {
                "已有操作正在进行。"
            } else {
                "来源信息不足，不能应用这个候选。"
            };
            w.open_alert_dialog(cx, move |d, _, _| {
                d.centered()
                    .title(title.clone())
                    .description(format!("{old}\n{next}\n{digest}\n{reason}"))
                    .ok_text("返回 Mod 列表")
            });
            return;
        }
        let request = verified.expect("verified before showing confirmation");
        let review = self.review();
        w.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let request = request.clone();
            let review = review.clone();
            d.confirm()
                .centered()
                .title(title.clone())
                .description(format!(
                    "{old}\n{next}\n{digest}\n只有下载校验通过后才替换本实例文件。"
                ))
                .ok_text("确认更新")
                .cancel_text("返回 Mod 列表")
                .on_ok(move |_, _, cx| {
                    let request = request.clone();
                    let _ = owner.update(cx, |s, cx| s.apply_update(request, review.clone(), cx));
                    true
                })
        });
    }
}
fn update_label(state: ModUpdateState) -> &'static str {
    match state {
        ModUpdateState::UpToDate => "已是最新兼容版本",
        ModUpdateState::UpdateAvailable => "有兼容更新",
        ModUpdateState::NoCompatibleRelease => "没有兼容发行版",
        ModUpdateState::SourceUnknown => "来源未确认",
        ModUpdateState::CheckFailed => "更新检查失败",
    }
}

impl Render for ModDesk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.blocked();
        let show = self.visible_rows.len();
        let list = uniform_list(
            "local-mods-rows",
            show,
            cx.processor(|s, range: Range<usize>, _, cx| {
                let Some(i) = &s.listing else {
                    return Vec::new();
                };
                range
                    .filter_map(|index| s.visible_rows.get(index))
                    .map(|&index| s.mod_row(&i.listing.rows[index], cx))
                    .collect::<Vec<_>>()
            }),
        )
        .w_full()
        .track_scroll(&self.scroll)
        .h(px(
            (ROW_HEIGHT * show as f32).min((w.viewport_size().height.as_f32() * 0.55).max(200.))
        ));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w(px(196.)).child(
                            Input::new(&self.query)
                                .id("local-mod-query")
                                .aria_label("搜索模组")
                                .cleanable(true)
                                .prefix(crate::ui::icon(IconName::Search)),
                        ),
                    )
                    .child(
                        Button::new("open-local-mods")
                            .ghost()
                            .icon(crate::ui::icon(IconName::FolderOpen))
                            .accessibility_label("打开模组文件夹")
                            .tooltip("打开模组文件夹")
                            .disabled(self.listing.is_none())
                            .on_click(cx.listener(|s, _, _, cx| s.folder(None, cx))),
                    )
                    .child(
                        Button::new("refresh-mods")
                            .ghost()
                            .icon(crate::ui::icon(IconName::RefreshCw))
                            .accessibility_label("刷新模组列表")
                            .tooltip("重新读取本地文件")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.reload(cx))),
                    )
                    .child(
                        Button::new("open-player-server-declaration")
                            .ghost()
                            .tooltip("检查加入服务器需要的模组和版本")
                            .label("入服核对")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                use super::super::checklist::{self, Purpose, Target};
                                checklist::open(
                                    Target {
                                        id: s.id.clone(),
                                        name: None,
                                        directory: s.data.clone(),
                                        service: s.service.clone(),
                                        files: s.files.clone(),
                                    },
                                    Purpose::Declaration,
                                    w,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("import-local-mod")
                            .outline()
                            .label("从文件添加")
                            .disabled(busy || !self.writable())
                            .on_click(cx.listener(|s, _, _, cx| s.choose_jar(cx))),
                    )
                    .child(
                        Button::new("browse-instance-mods")
                            .primary()
                            .icon(crate::ui::icon(IconName::Compass))
                            .label("查找模组")
                            .tooltip("查找适合这个游戏版本的模组")
                            .disabled(busy || !self.writable())
                            .on_click(
                                cx.listener(|s, _, _, cx| cx.emit(Navigate::Browse(s.id.clone()))),
                            ),
                    ),
            )
            .children(self.listing.as_ref().filter(|i| i.shared).map(|_| {
                status(
                    "mods-shared",
                    "多个游戏版本共用这个模组文件夹。开启版本隔离后，就能单独管理这里的模组。"
                        .into(),
                    false,
                    cx,
                )
            }))
            .children(
                self.listing
                    .as_ref()
                    .filter(|i| !matches!(i.updates_allowed, Ok(true)))
                    .map(|i| {
                        muted(
                            match &i.updates_allowed {
                                Ok(false) => "此版本已关闭模组更新。".into(),
                                Err(e) => format!("未能读取实例更新设置：{e}"),
                                _ => String::new(),
                            },
                            cx,
                        )
                    }),
            )
            .when(
                self.listing
                    .as_ref()
                    .is_some_and(|i| !i.listing.rows.is_empty()),
                |d| d.child(self.filter_strip(cx)),
            )
            .children(self.confirm.as_ref().map(|p| self.impact_panel(p, cx)))
            .when(
                self.confirm.is_none()
                    && (self.notice.is_some()
                        || self.error.is_some()
                        || !self.feedback.failed.is_empty()
                        || self.feedback.undo.is_some()
                        || self
                            .listing
                            .as_ref()
                            .is_some_and(|i| !i.listing.issues.is_empty())),
                |d| d.child(self.feedback_bar(cx)),
            )
            .children(self.last_task.as_ref().map(|job| {
                div().flex().child(
                    Button::new("mod-update-task")
                        .outline()
                        .label("查看更新任务")
                        .on_click(cx.listener({
                            let job = job.clone();
                            move |_, _, _, cx| cx.emit(Navigate::Tasks(job.clone()))
                        })),
                )
            }))
            .when(show > 0, |d| d.child(list))
            .when(show == 0, |d| {
                let text = match &self.listing {
                    None if busy => "正在读取本地模组…",
                    None => "没能读取模组列表，请点击刷新重试。",
                    Some(_) if self.filter == Filter::Updates && self.updates.is_none() => {
                        "检查兼容更新后可在这里查看结果。"
                    }
                    Some(i) if i.listing.rows.is_empty() => "这个版本还没有安装模组",
                    Some(_) => "没有符合条件的模组",
                };
                let empty = self
                    .listing
                    .as_ref()
                    .is_some_and(|i| i.listing.rows.is_empty());
                d.child(
                    crate::ui::panel(cx)
                        .items_center()
                        .gap_3()
                        .py_6()
                        .child(
                            Icon::from(IconName::Puzzle)
                                .size(px(33.))
                                .text_color(cx.theme().primary),
                        )
                        .child(heading(text))
                        .when(empty && self.writable(), |d| {
                            d.child(muted(
                                "从资源库找适配当前版本的模组，也可以安装本机文件。",
                                cx,
                            ))
                        })
                        .when(!empty && !busy && self.listing.is_some(), |d| {
                            d.child(
                                Button::new("clear-mod-filters")
                                    .outline()
                                    .label("显示全部模组")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.filter = Filter::All;
                                        s.query.update(cx, |i, cx| i.set_value("", w, cx));
                                        s.index(true, cx);
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
    }
}
