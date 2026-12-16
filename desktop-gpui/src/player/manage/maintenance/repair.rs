use super::*;
use gpui_kit::component::Disableable;
use ylmcl_contract::PackRepairPreview;

struct Review {
    plan: PackRepairPreview,
    missing: usize,
    unavailable: bool,
    request_id: String,
    source: Option<PathBuf>,
    evidence: Vec<Entity<Evidence>>,
}

pub(super) struct Repair {
    target: Target,
    source: Option<PathBuf>,
    review: Option<Review>,
    reading: bool,
    picking: bool,
    writing: bool,
    notice: Option<String>,
    error: Option<String>,
}

impl Repair {
    pub(super) fn new(target: Target, cx: &mut Context<Self>) -> Self {
        let mut s = Self {
            target,
            source: None,
            review: None,
            reading: false,
            picking: false,
            writing: false,
            notice: None,
            error: None,
        };
        s.read(cx);
        s
    }

    pub(super) fn committing(&self) -> bool {
        self.writing
    }

    fn blocked(&self) -> bool {
        self.writing || self.reading || self.picking
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.blocked() {
            return;
        }
        self.reading = true;
        self.review = None;
        self.error = None;
        cx.notify();
        let target = self.target.clone();
        let source = self.source.clone();
        cx.spawn(async move |view, cx| {
            let copy = source.clone();
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .pack_repair_from_preview(&target.instance.id, copy.as_deref())
                        .await
                })
                .await
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.reading = false;
                match result {
                    Ok(plan) => {
                        s.review = plan.map(|mut plan| {
                            let missing = plan.missing.len();
                            let unavailable = !plan.unavailable.is_empty();
                            let refs = if plan.retained {
                                "其他外链文件 · 保留原件参考"
                            } else {
                                "其他外链文件 · 仅记录路径"
                            };
                            let groups = [
                                (
                                    "repair-missing",
                                    "将补回",
                                    std::mem::take(&mut plan.missing),
                                ),
                                (
                                    "repair-changed",
                                    "已修改或停用 · 保留现状",
                                    std::mem::take(&mut plan.changed),
                                ),
                                (
                                    "repair-unavailable",
                                    "需要原包或备份",
                                    std::mem::take(&mut plan.unavailable),
                                ),
                                (
                                    "repair-references",
                                    refs,
                                    std::mem::take(&mut plan.reference_files),
                                ),
                            ]
                            .into_iter()
                            .filter_map(|(key, title, lines)| evidence(key, title, lines, cx))
                            .collect();
                            Review {
                                plan,
                                missing,
                                unavailable,
                                request_id: uuid::Uuid::new_v4().to_string(),
                                source,
                                evidence: groups,
                            }
                        })
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        self.pick_input(None, cx)
    }
    fn pick_input(&mut self, source: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.blocked() {
            return;
        }
        self.picking = true;
        self.error = None;
        cx.notify();
        let selected = archive_picker("选择当时的整合包", source, cx);
        cx.spawn(async move |view, cx| {
            let result = selected.await;
            let _ = view.update(cx, |s, cx| {
                s.picking = false;
                match result {
                    Ok(Some(source)) => {
                        s.source = Some(source);
                        s.notice = None;
                        s.read(cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn repair(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review.as_ref().filter(|r| r.missing > 0) else {
            return;
        };
        if self.blocked() {
            return;
        }
        let token = review.plan.plan_token.clone();
        let source = review.source.clone();
        let request = review.request_id.clone();
        let target = self.target.clone();
        self.writing = true;
        self.error = None;
        self.notice = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .repair_pack_from(&target.instance.id, &token, &request, source.as_deref())
                        .await
                })
                .await
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match result {
                    Ok(restored) => {
                        s.notice = Some(format!("已补回 {restored} 个文件。"));
                        s.read(cx);
                    }
                    Err(e) => {
                        // A stale source or changed targets are refused by the
                        // engine. Re-read before offering another write.
                        s.review = None;
                        s.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Repair {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.blocked();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(crate::intake::form_target(
                cx,
                |s, paths: &ExternalPaths, w, cx| {
                    if s.blocked() || s.source.is_some() {
                        return;
                    }
                    crate::intake::modal_file(
                        paths,
                        &s.target.files,
                        w,
                        cx,
                        |s, kind, path, w, cx| {
                            if s.blocked() || s.source.is_some() {
                                return;
                            }
                            if matches!(kind, ylmcl_app::intake::Kind::Pack(_)) {
                                s.pick_input(Some(path), cx)
                            } else {
                                w.push_notification("请拖入需要核对的整合包。", cx)
                            }
                        },
                    );
                },
            ))
            .child(quiet(
                "只补已核对的缺失文件。已修改或停用的文件、存档和私人配置保留现状。",
                cx,
            ));
        if self.source.is_some() || self.review.as_ref().is_some_and(|r| r.unavailable) {
            body = body
                .children(
                    self.source
                        .as_ref()
                        .map(|p| quiet(format!("本次选用：{}", p.display()), cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("choose-repair-source")
                                .outline()
                                .label(if self.source.is_some() {
                                    "重新选择原包…"
                                } else {
                                    "我找回了当时的原包…"
                                })
                                .disabled(disabled)
                                .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
                        )
                        .when(self.source.is_some(), |d| {
                            d.child(
                                Button::new("clear-repair-source")
                                    .ghost()
                                    .label("取消选用这份原包")
                                    .disabled(disabled)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.source = None;
                                        s.notice = None;
                                        s.read(cx);
                                    })),
                            )
                        }),
                );
        }
        if let Some(r) = &self.review {
            let status = if r.plan.retained {
                format!("导入时保留了原包与材料 · {}", bytes(r.plan.retained_bytes))
            } else {
                "已记录原包指纹和文件清单，本机未另存原包。".into()
            };
            body = body
                .child(
                    div()
                        .id("repair-ready")
                        .test_support()
                        .role(Role::Status)
                        .child(status),
                )
                .child(format!("{} 项一致 · 可补回 {} 项", r.plan.same, r.missing))
                .children(r.evidence.iter().cloned())
                .when(r.plan.external_components > 0, |d| {
                    d.child(quiet(
                        format!(
                            "另有 {} 项外部组件归档，完整重建时仍需核对来源。",
                            r.plan.external_components
                        ),
                        cx,
                    ))
                })
                .child(quiet(format!("原包 SHA-1  {}", r.plan.source_sha1), cx));
        } else if self.reading {
            body = body.child(message(
                "repair-reading",
                "正在逐项核对这份游戏的文件…",
                false,
                cx,
            ));
        } else if self.error.is_none() {
            body = body.child(message(
                "repair-no-record",
                "没有找到导入时的修复记录。可从原包或备份找回私人内容；新版压缩包可以并排导入。",
                false,
                cx,
            ));
        }
        body = body
            .children(
                self.notice
                    .as_ref()
                    .map(|v| message("repair-notice", v.clone(), false, cx)),
            )
            .children(
                self.error
                    .as_ref()
                    .map(|e| message("repair-error", e.clone(), true, cx)),
            );
        let count = self.review.as_ref().map_or(0, |r| r.missing);
        surface(
            w,
            body,
            actions(cx)
                .child(
                    Button::new("refresh-repair")
                        .outline()
                        .label("重新核对")
                        .disabled(disabled)
                        .on_click(cx.listener(|s, _, _, cx| s.read(cx))),
                )
                .child(
                    Button::new("close-pack-repair")
                        .ghost()
                        .label("关闭")
                        .disabled(self.writing)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .when(count > 0, |d| {
                    d.child(
                        Button::new("apply-pack-repair")
                            .primary()
                            .disabled(disabled)
                            .label(if self.writing {
                                "正在补回…".into()
                            } else {
                                format!("补回这 {count} 个文件")
                            })
                            .on_click(cx.listener(|s, _, _, cx| s.repair(cx))),
                    )
                }),
        )
    }
}
