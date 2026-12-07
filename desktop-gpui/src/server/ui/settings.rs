use super::*;
impl Workspace {
    pub(super) fn preferences(&self, cx: &Context<Self>) -> Div {
        let Some(info) = &self.details else {
            return small("正在读取工作台设置…", cx);
        };
        let mut result = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section("概况中显示的内容", cx));
        for (ix, key) in info.order.iter().enumerate() {
            let (key, label) = match key.as_str() {
                "showWorlds" => ("showWorlds", "世界"),
                "showBackups" => ("showBackups", "最近备份"),
                "showMaintenance" => ("showMaintenance", "下次维护"),
                _ => continue,
            };
            let mut row =
                div()
                    .w(px(450.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div().flex_1().child(
                            Checkbox::new(key)
                                .label(label)
                                .checked(info.sections.iter().any(|v| v == key))
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, v, _, cx| {
                                    s.set_preference(key, json!(*v), cx)
                                })),
                        ),
                    );
            for (delta, caption) in [(-1isize, "上移"), (1, "下移")] {
                let next = ix
                    .checked_add_signed(delta)
                    .filter(|&i| i < info.order.len());
                let order = info.order.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("{key}-{caption}")))
                        .ghost()
                        .label(caption)
                        .accessibility_label(format!("{label}{caption}"))
                        .disabled(self.writing || next.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(next) = next {
                                let mut order = order.clone();
                                order.swap(ix, next);
                                s.set_preference("order", json!(order), cx)
                            }
                        })),
                );
            }
            result = result.child(row)
        }
        result.child(self.client_links_settings(info, cx))
    }
    pub(super) fn setup(&self, cx: &Context<Self>) -> Div {
        let Some(info) = &self.details else {
            return small("正在读取启动配置…", cx);
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section("Java 与开服程序", cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_6()
                    .child(
                        div()
                            .flex_1()
                            .min_w(rems(19.))
                            .max_w_full()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(small("Java", cx))
                            .child(div().child(info.java.as_ref().map_or_else(
                                || {
                                    if info.details.version.is_some() {
                                        "按游戏版本自动准备".into()
                                    } else {
                                        "未识别游戏版本，可选择本机 Java。".into()
                                    }
                                },
                                |p| p.display().to_string(),
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        Button::new("choose-java")
                                            .outline()
                                            .label("选择 Java 可执行文件")
                                            .disabled(self.writing)
                                            .on_click(
                                                cx.listener(|s, _, _, cx| s.choose(Pick::Java, cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("auto-java")
                                            .ghost()
                                            .label("使用自动 Java")
                                            .disabled(self.writing || info.java.is_none())
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.set_preference("java", Value::Null, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(rems(19.))
                            .max_w_full()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(small("开服程序", cx))
                            .child(
                                div().h_9().max_w(rems(25.)).child(
                                    Select::new(&self.jar_picker)
                                        .accessibility_label("开服程序")
                                        .placeholder("选择目录中的 JAR")
                                        .disabled(info.details.jars.is_empty() || self.writing),
                                ),
                            )
                            .child(small(
                                info.jar.as_ref().map_or_else(
                                    || {
                                        if info.details.jars.is_empty() {
                                            "目录里没有可选的 JAR；仍可保存 JVM 参数。".into()
                                        } else {
                                            "选择用来开服的 JAR，而不是模组或插件。".into()
                                        }
                                    },
                                    |jar| format!("当前启动目标：{jar}"),
                                ),
                                cx,
                            )),
                    ),
            )
            .children(self.workshop.as_ref().and_then(|w| w.startup_view()))
    }
}
