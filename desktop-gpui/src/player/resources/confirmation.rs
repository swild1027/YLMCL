use super::*;
use ylmcl_contract::{AcquisitionAvailability as Availability, DependencyKind};
impl Resources {
    pub(super) fn confirmation(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.chosen else { return div() };
        let fields = self.install_fields();
        let t = cx.theme().clone();
        let pack = self.category == Cat::Modpack;
        let mut d = ui::column()
            .flex()
            .flex_col()
            .gap_3()
            .child(ui::section(
                self.project
                    .as_ref()
                    .map(|p| p.localized_title.as_ref().unwrap_or(&p.title).clone())
                    .unwrap_or_default(),
            ))
            .child(format!(
                "{} · Minecraft {}",
                f.version_name.as_ref().unwrap_or(&f.file_name),
                self.game_id.as_deref().unwrap_or("")
            ))
            .child(
                div()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .child(format!(
                        "{} · {} · {}",
                        f.file_name,
                        f.published_at
                            .as_deref()
                            .and_then(|s| s.get(..10))
                            .unwrap_or("发布日期未提供"),
                        f.size_bytes
                            .map_or_else(|| "大小未提供".into(), crate::transfers::bytes)
                    )),
            );
        if !pack
            && let Some(p) = &self.project
            && let Some(label) = cx
                .global::<crate::preferences::Preferences>()
                .naming
                .label(p.localized_title.as_ref().unwrap_or(&p.title))
        {
            match AppService::resource_install_name(
                &f.file_name,
                Some(&label),
                self.category == Cat::DataPack,
            ) {
                Ok(name) => d = d.child(format!("新文件名：{name}（已安装的文件保留原名）")),
                Err(e) => d = d.child(e.message),
            }
        }
        if pack {
            d = d.child("新实例名称").child(
                Input::new(&fields.name)
                    .aria_label("新实例名称")
                    .disabled(self.installing),
            );
            for (label, e) in [
                ("游戏 Java（可选）", &fields.game_java),
                ("安装器 Java（可选）", &fields.installer_java),
            ] {
                if label.starts_with("安装器")
                    && !f
                        .loaders
                        .iter()
                        .any(|v| matches!(v.as_str(), "forge" | "neoforge"))
                {
                    continue;
                }
                let field = e.clone();
                d = d.child(label).child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(e).aria_label(label).disabled(self.installing)),
                        )
                        .child(
                            Button::new(label)
                                .outline()
                                .label("浏览")
                                .accessibility_label(format!("选择{label}"))
                                .disabled(self.installing)
                                .on_click(cx.listener(move |_, _, w, cx| {
                                    crate::catalog::plan::choose_path(field.clone(), w, cx)
                                })),
                        ),
                )
            }
        } else {
            d = d.child(ui::row().child(div().font_weight(FontWeight::SEMIBOLD).child("安装到"))
                .child(ui::explain("install-target-guide","安装目标",
                    "只有已安装且符合当前版本条件的游戏会出现在这里。",
                    "选择目标后仍需确认。数据包只写入所选世界，其他资源按游戏目录和隔离设置安装。",cx))).child(
                div().h(px(36.)).child(
                    Field::new(&fields.destination)
                        .accessibility_label("目标实例")
                        .placeholder("选择已安装且适配的实例")
                        .disabled(self.installing),
                ),
            );
            if self.target_id.is_none() {
                d = d
                    .child(ui::message(
                        "没有匹配的游戏。可以先安装适配的游戏版本，或返回重新选择发行版。",
                        false,
                        cx,
                    ))
                    .child(
                        div().child(
                            Button::new("get-compatible-instance")
                                .outline()
                                .label("前往原版游戏")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    w.close_dialog(cx);
                                    let _ = s.owner.update(cx, |d, cx| d.open_catalog(w, cx));
                                })),
                        ),
                    )
            }
            if self.category == Cat::DataPack {
                let rows = self.worlds.as_deref().unwrap_or_default();
                picker::sync(
                    &fields.world,
                    rows.iter().map(|v| Choice::new(v, v, "")).collect(),
                    self.world_id.as_ref(),
                    w,
                    cx,
                );
                d = d.child("目标世界").child(
                    div().h(px(36.)).child(
                        Field::new(&fields.world)
                            .accessibility_label("目标世界")
                            .placeholder(if self.world_loading {
                                "正在读取世界…"
                            } else if rows.is_empty() {
                                "没有可用的世界"
                            } else {
                                "选择一个世界"
                            })
                            .disabled(self.installing || rows.is_empty()),
                    ),
                );
                if let Err(e) = &self.worlds {
                    d = d.child(e.clone()).child(
                        div().child(
                            Button::new("retry-worlds")
                                .outline()
                                .label("重新读取世界")
                                .on_click(cx.listener(|s, _, _, cx| s.read_worlds(cx))),
                        ),
                    )
                } else if rows.is_empty() && !self.world_loading && self.target_id.is_some() {
                    d = d.child("先进入该实例创建世界。数据包不会写入其他世界。")
                }
            }
        }
        let embedded = f
            .dependencies
            .iter()
            .filter(|d| d.kind == DependencyKind::Embedded)
            .count();
        if pack || embedded > 0 {
            let notice = if embedded > 0 {
                format!(
                    "来源标明内嵌 {embedded} 项依赖，会随文件一同安装。仅安装你信任的内容，Mod 可读写本机文件。"
                )
            } else {
                "整合包可能包含会以你的权限运行的安装器和 Mod，请先核对来源。".to_owned()
            };
            d = d.child(div().text_sm().child(notice));
        }
        for dep in &f.dependencies {
            if dep.kind != DependencyKind::Embedded {
                d = d.child(format!(
                    "{}：{}",
                    match dep.kind {
                        DependencyKind::Required => "必需依赖",
                        DependencyKind::Optional => "可选依赖",
                        DependencyKind::Incompatible => "不兼容",
                        DependencyKind::Embedded => unreachable!("embedded files excluded"),
                    },
                    match (&dep.project_id, &dep.file_id) {
                        (Some(project), Some(id)) => format!("{project} · 指定发行版 {id}"),
                        (None, Some(id)) => format!("指定发行版 {id}"),
                        (Some(project), None) => project.clone(),
                        (None, None) => "来源未给出可核对的对象".into(),
                    }
                ));
            }
        }
        let downloadable = matches!(
            f.availability,
            Availability::Supported | Availability::CompatibilityUnknown
        );
        if !downloadable {
            d = d.child(
                div()
                    .text_color(t.danger)
                    .child("此发行版受来源限制或尚未适配，不能在此安装。"),
            )
        }
        d.children(self.files_error.clone()).child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("cancel-file")
                        .outline()
                        .label("取消")
                        .disabled(self.installing)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.chosen = None;
                            w.close_dialog(cx);
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("confirm-file")
                        .primary()
                        .h(px(37.))
                        .icon(ui::icon(IconName::Download))
                        .label(if pack {
                            "下载并安装整合包"
                        } else {
                            "确认安装"
                        })
                        .disabled(
                            self.installing
                                || !downloadable
                                || if pack {
                                    fields.name.read(cx).value().trim().is_empty()
                                } else {
                                    self.target_id.is_none()
                                        || self.category == Cat::DataPack && self.world_id.is_none()
                                },
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.install(cx))),
                ),
        )
    }
}
