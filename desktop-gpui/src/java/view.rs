use super::*;
use crate::{picker::Field, ui};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
};
fn muted(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
fn major_title(s: &str) -> Div {
    div()
        .text_size(px(18.))
        .font_weight(FontWeight::BOLD)
        .child(s.to_owned())
}
fn section(cx: &App) -> Div {
    ui::panel(cx).gap(px(11.))
}
fn field(label: &'static str, p: &Picker, placeholder: &'static str, disabled: bool) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_sm().child(label))
        .child(
            div().h(px(36.)).child(
                Field::new(p)
                    .accessibility_label(label)
                    .placeholder(placeholder)
                    .disabled(disabled),
            ),
        )
}
fn glyph(i: I) -> Icon {
    Icon::from(i).size(px(16.))
}
impl Environment {
    fn runtime_row(&self, r: &JavaRuntime, ix: usize, narrow: bool, cx: &Context<Self>) -> Div {
        let path = r.path.clone();
        let rm = path.clone();
        let t = cx.theme();
        let version = r.version.clone().unwrap_or_else(|| "未知版本".into());
        let arch = match r.architecture.as_deref() {
            Some("x86_64") => "x64",
            Some("aarch64") => "ARM64",
            Some(a) => a,
            None => "",
        };
        let tag = div()
            .size(px(44.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.primary.opacity(0.16))
            .bg(t.primary.opacity(0.08))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_color(t.primary)
            .child(glyph(I::Coffee))
            .children(r.major.map(|m| {
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(m.to_string())
            }));
        let copy = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(runtime_title(r)),
            )
            .child(muted(
                if arch.is_empty() {
                    version.clone()
                } else {
                    format!("{version} · {arch}")
                },
                cx,
            ))
            .child(muted(path_text(&path), cx).text_size(px(12.)).truncate());
        let controls = div()
            .flex()
            .gap_1()
            .child(
                Button::new(("show-java-dir", ix))
                    .ghost()
                    .accessibility_label(format!(
                        "打开 Java {version} 所在文件夹 · {}",
                        path_text(&path)
                    ))
                    .tooltip(format!("打开所在文件夹\n{}", path_text(&path)))
                    .icon(glyph(I::FolderOpen))
                    .when(!narrow, |b| b.label("打开所在文件夹"))
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.runtime_action(path.clone(), false, cx)),
                    ),
            )
            .child(
                Button::new(("delete-java-dir", ix))
                    .ghost()
                    .accessibility_label(format!(
                        "删除 Java {version} 的安装目录 · {}",
                        path_text(&rm)
                    ))
                    .tooltip("移除这套 Java…\n先核对安装目录和受影响的游戏，确认后才删除。")
                    .icon(glyph(I::Trash))
                    .text_color(t.muted_foreground)
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.runtime_action(rm.clone(), true, cx)),
                    ),
            );
        div()
            .py(px(9.))
            .border_b_1()
            .border_color(t.border)
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(tag)
                    .child(copy),
            )
            .child(controls.flex_shrink_0())
    }
    fn instance_row(&self, r: &Row, narrow: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let id = r.instance.id.clone();
        let status = match &self.status {
            Read::Ready(ss) => ss.get(&id),
            _ => None,
        };
        let (label, attention) = status.map(status_label).unwrap_or_else(|| {
            (
                if matches!(self.status, Read::Loading) {
                    "正在匹配…"
                } else {
                    "未取得匹配结果"
                }
                .into(),
                false,
            )
        });
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .child(
                img(r.art.clone())
                    .size(px(34.))
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        Button::new(SharedString::from(format!("java-settings-{id}")))
                            .ghost()
                            .p_0()
                            .justify_start()
                            .h(px(24.))
                            .accessibility_label(format!("打开 {} 的版本设置", r.display_name()))
                            .tooltip(format!("{}\n打开这份游戏的启动设置", r.display_name()))
                            .max_w_full()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_left()
                                    .truncate()
                                    .child(r.display_name()),
                            )
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let id = id.clone();
                                s.navigate(cx, move |d, w, cx| {
                                    d.open_instance_settings(&id, w, cx)
                                });
                            })),
                    )
                    .child(muted(crate::player::subtitle(&r.instance), cx).truncate()),
            );
        let aligned = div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .child(text)
            .child(muted(label, cx).min_w(px(95.)).when(attention, |d| {
                d.text_color(t.foreground).font_weight(FontWeight::SEMIBOLD)
            }));
        let mut line = div()
            .py(px(12.))
            .px(px(4.))
            .border_b_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap_1();
        let select = self
            .fields
            .get(&r.instance.id)
            .filter(|_| status.is_some())
            .map(|f| {
                div()
                    .when(narrow, |d| d.w_full().pl(px(46.)))
                    .when(!narrow, |d| d.w(relative(0.30)))
                    .h(px(38.))
                    .child(
                        Field::new(&f.picker)
                            .accessibility_label(format!("{} 的 Java", r.display_name()))
                            .menu_width(px(380.))
                            .disabled(self.busy),
                    )
            });
        line = line.child(
            div()
                .flex()
                .gap_3()
                .when(narrow, |d| d.flex_col())
                .when(!narrow, |d| d.items_center())
                .child(aligned.flex_1())
                .children(select),
        );
        if let Some(s) = status {
            if let Some(issue) = &s.policy_issue {
                line = line.child(muted(issue.clone(), cx).pl(px(46.)))
            } else if s.runtime.as_ref().and_then(|r| r.major).is_some_and(|m| {
                !s.compatible_majors.is_empty() && !s.compatible_majors.contains(&m)
            }) {
                line = line.child(
                    muted(
                        format!(
                            "需要 Java {}",
                            s.compatible_majors
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(" / ")
                        ),
                        cx,
                    )
                    .pl(px(46.)),
                )
            }
            if s.runtime.is_none()
                && s.selection != JavaSelection::Bundled
                && let Some(m) = s.recommended_major
            {
                line = line.child(
                    div().flex().pl(px(46.)).child(
                        Button::new(SharedString::from(format!(
                            "java-recommend-{}",
                            r.instance.id
                        )))
                        .outline()
                        .h(px(34.))
                        .icon(glyph(I::Download))
                        .label(format!("下载 Java {m}"))
                        .tooltip("查看匹配的 Java 版本，确认后再下载")
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.catalog_open(Some(m), true, w, cx)),
                        ),
                    ),
                )
            }
        }
        line
    }
    fn problem(
        &self,
        label: &'static str,
        reason: &str,
        inventory: bool,
        cx: &Context<Self>,
    ) -> Div {
        let err = reason.to_owned();
        div()
            .py_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id("java-error")
                    .role(Role::Alert)
                    .text_color(cx.theme().danger)
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new(("java-reason", inventory as usize))
                            .ghost()
                            .label(if self.show_reason {
                                "收起原因"
                            } else {
                                "查看读取原因"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_reason = !s.show_reason;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new(("java-retry", inventory as usize))
                            .outline()
                            .label("重试")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if inventory {
                                    s.inventory_read(InventoryAction::Enter, cx)
                                } else {
                                    s.read_status(cx)
                                }
                            })),
                    ),
            )
            .when(self.show_reason, |d| d.child(muted(err, cx)))
    }
    fn catalog_view(&self, narrow: bool, w: &Window, cx: &Context<Self>) -> AnyElement {
        let c = &self.catalog;
        let mut sec = div()
            .id("java-catalog-anchor")
            .flex()
            .flex_col()
            .gap_3()
            .child(
                c.fold
                    .button("java-catalog", "下载并安装 Java", w, cx)
                    .track_focus(&self.anchor_focus)
                    .on_click(cx.listener(|s, _, w, cx| s.catalog_open(None, false, w, cx))),
            );
        if !c.fold.open() {
            return sec.into_any_element();
        }
        let fields = div()
            .flex()
            .items_center()
            .gap_4()
            .when(narrow, |d| d.flex_wrap())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w(px(178.))
                    .child(
                        img(c.logo.clone())
                            .size(px(44.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Eclipse Temurin"),
                            )
                            .child({
                                let major = c.major.map_or_else(
                                    || "OpenJDK 发行版".to_owned(),
                                    |m| format!("Java {m}"),
                                );
                                muted(major.clone(), cx)
                                    .id("java-selected-major")
                                    .test_support()
                                    .role(Role::Label)
                                    .aria_label(major)
                            }),
                    ),
            )
            .child(field("主版本", &c.majors, "选择 Java 主版本", false))
            .child(field(
                "具体版本",
                &c.packages,
                if c.major.is_none() {
                    "请先选择主版本"
                } else {
                    match c.releases {
                        Read::Failed(_) => "读取失败",
                        Read::Loading => "正在查询…",
                        Read::Ready(_) => "没有可下载的包",
                    }
                },
                !matches!(&c.releases,Read::Ready(rs) if !rs.is_empty()),
            ));
        sec = sec.child(fields);
        if c.major.is_some() {
            match &c.releases{Read::Loading=>sec=sec.child(muted("正在读取发行版本…",cx).id("release-loading").role(Role::Status)),Read::Failed(e)=>sec=sec.child(div().flex().gap_3().items_center().child(div().min_w_0().flex_1().child("无法读取 Java 版本列表").child(muted(e.clone(),cx))).child(Button::new("retry-java-catalog").outline().label("重新查询").on_click(cx.listener(|s,_,_,cx|s.fetch_catalog(cx))))),Read::Ready(rs) if rs.is_empty()=>sec=sec.child(muted("当前没有符合条件的安装包。可以选择其他 Java 主版本，或在高级选项中更换包类型和发布渠道。",cx)),Read::Ready(_)=>{}}
        }
        if let Some(r) = self.picked_release() {
            let installed = matches!(&self.inventory,Read::Ready(rs) if rs.iter().any(|j|j.managed_id.as_ref()==Some(&r.id)));
            let job = c.jobs.get(&r.id).cloned();
            sec = sec.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(muted(
                        format!(
                            "{} · {}{}",
                            if r.image_type == JavaImageType::Jre {
                                "JRE"
                            } else {
                                "JDK"
                            },
                            catalog::release_label(r),
                            if c.image.is_none() && r.image_type == JavaImageType::Jdk {
                                " · 当前来源无对应 JRE"
                            } else {
                                ""
                            }
                        ),
                        cx,
                    ))
                    .child(if let Some(job) = job {
                        Button::new("java-job")
                            .outline()
                            .label("查看下载任务")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let job = job.clone();
                                s.navigate(cx, move |d, _, cx| d.open_transfers(Some(job), cx));
                            }))
                    } else {
                        Button::new("install-java")
                            .primary()
                            .icon(glyph(I::Download))
                            .label(if installed {
                                "已安装"
                            } else {
                                "下载并安装"
                            })
                            .disabled(self.busy || installed)
                            .on_click(cx.listener(|s, _, _, cx| s.install(cx)))
                    }),
            );
        }
        sec = sec.child(
            c.advanced
                .button("java-advanced", "高级选项", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.catalog.advanced.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if c.advanced.open() {
            sec = sec.child(
                div()
                    .flex()
                    .gap_3()
                    .child(field("包类型", &c.images, "选择包类型", false))
                    .child(field("发布渠道", &c.channels, "选择渠道", false)),
            )
        }
        sec.into_any_element()
    }
}
impl Render for Environment {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.refresh_pending && self.visible && !self.busy {
            self.refresh_pending = false;
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |s, cx| s.inventory_read(InventoryAction::Enter, cx));
            });
        }
        let narrow = w.viewport_size().width < px(1060.);
        let theme = cx.theme();
        let rule = theme.border;
        let mut inventory = section(cx).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(major_title("本机 Java"))
                        .children(match &self.inventory {
                            Read::Ready(rs) => Some(muted(format!("· {} 个", rs.len()), cx)),
                            _ => None,
                        }),
                )
                .child(
                    Button::new("download-java")
                        .outline()
                        .h(px(36.))
                        .icon(glyph(I::Download))
                        .label("下载 Java")
                        .on_click(cx.listener(|s, _, w, cx| s.catalog_open(None, true, w, cx))),
                ),
        );
        inventory = inventory.child(match &self.inventory {
            Read::Loading => div().child(
                muted("正在查找 Java…", cx)
                    .py_3()
                    .id("inventory-loading")
                    .role(Role::Status),
            ),
            Read::Failed(e) => self.problem("无法读取本机 Java 清单。", e, true, cx),
            Read::Ready(rs) if rs.is_empty() => muted(
                "未找到可运行的 Java。你可以下载安装，或添加本机已有的 Java。",
                cx,
            )
            .py_3(),
            Read::Ready(rs) => div().border_t_1().border_color(rule).children(
                rs.iter()
                    .enumerate()
                    .map(|(i, r)| self.runtime_row(r, i, narrow, cx)),
            ),
        });
        let mut games=section(cx).child(ui::row().child(major_title("各游戏使用的 Java"))
            .child(ui::explain("java-selection-guide","自动匹配",
                "不同游戏版本可能需要不同的 Java。没有特殊要求时，让启动器自动选择。",
                "改动这里的选项只影响对应的游戏。手动固定路径后，移动文件或删除 Java 可能让这份游戏无法启动。",cx)));
        if let Read::Failed(e) = &self.status {
            games = games.child(self.problem("无法读取实例的 Java 状态。", e, false, cx))
        }
        if self.rows.is_empty() {
            games = games.child(muted("还没有游戏实例。", cx).py_3())
        } else {
            games = games.child(
                div()
                    .border_t_1()
                    .border_color(rule)
                    .children(self.rows.iter().map(|r| self.instance_row(r, narrow, cx))),
            )
        }
        div()
            .flex()
            .flex_col()
            .gap(px(17.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .pb(px(3.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(ui::heading("Java 环境"))
                            .child(ui::note(
                                "先看游戏是否匹配。找不到可用版本时，可以添加本机 Java 或下载。",
                                cx,
                            ))
                            .children(
                                self.notice
                                    .clone()
                                    .map(|n| muted(n, cx).id("java-notice").role(Role::Status)),
                            )
                            .children(self.error.clone().map(|e| {
                                div()
                                    .id("java-error")
                                    .role(Role::Alert)
                                    .text_color(theme.danger)
                                    .child(e)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("rescan-java")
                                    .outline()
                                    .h(px(36.))
                                    .icon(glyph(I::RefreshCw))
                                    .label("重新扫描")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.inventory_read(InventoryAction::Scan, cx)
                                    })),
                            )
                            .child(
                                Button::new("add-java")
                                    .outline()
                                    .tooltip("选择本机已有的 Java 程序，先读取版本再加入列表")
                                    .h(px(36.))
                                    .icon(glyph(I::Plus))
                                    .label("添加 Java")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.choose_java(cx))),
                            ),
                    ),
            )
            .child(games)
            .child(inventory)
            .child(self.catalog_view(narrow, w, cx))
    }
}
