use super::*;
use gpui_kit::component::{
    Disableable,
    input::{Input, InputEvent, InputState},
};
use ylmcl_contract::MaterialExplanation;

pub(super) struct Origin {
    target: Target,
    path: Entity<InputState>,
    _input: Subscription,
    loading: bool,
    result: Option<MaterialExplanation>,
    documents: Option<Entity<Evidence>>,
    error: Option<String>,
}

impl Origin {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("例如 libraries/…"));
        let input = cx.subscribe(&path, |s: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let query = s.path.read(cx).value().trim().to_owned();
                s.query(query, cx);
            }
        });
        let mut s = Self {
            target,
            path,
            _input: input,
            loading: false,
            result: None,
            documents: None,
            error: None,
        };
        s.query(String::new(), cx);
        s
    }

    fn query(&mut self, path: String, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        self.result = None;
        self.documents = None;
        cx.notify();
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let id = target.instance.id;
            let app = target.app;
            let result = target
                .files
                .run_async(async move {
                    app.explain_material(&id, (!path.is_empty()).then_some(path.as_str()))
                        .await
                })
                .await
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.loading = false;
                match result {
                    Ok(result) => {
                        s.documents = result.as_ref().and_then(|r| {
                            evidence(
                                "material-publication",
                                "发布编号与输入摘要",
                                std::iter::once(r.publication.clone()).chain(
                                    r.documents
                                        .iter()
                                        .map(|(key, digest)| format!("{key} · {digest}")),
                                ),
                                cx,
                            )
                        });
                        s.result = result;
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Origin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.target.instance.name.clone()),
            )
            .child(quiet(
                "查的是最近一次安装记录，不是对当前磁盘文件重新计算哈希。",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child("游戏目录内的文件路径")
                            .child(
                                Input::new(&self.path)
                                    .id("material-path")
                                    .aria_label("游戏目录内的文件路径")
                                    .disabled(self.loading),
                            ),
                    )
                    .child(
                        Button::new("query-material")
                            .outline()
                            .label("查询安装记录")
                            .disabled(self.loading)
                            .on_click(cx.listener(|s, _, _, cx| {
                                let query = s.path.read(cx).value().trim().to_owned();
                                s.query(query, cx);
                            })),
                    ),
            );
        if self.loading {
            body = body.child(message("material-reading", "正在读取安装记录…", false, cx));
        } else if let Some(e) = &self.error {
            body = body.child(message("material-error", e.clone(), true, cx));
        } else if let Some(result) = &self.result {
            body = body.child(
                div()
                    .id("material-result")
                    .test_support()
                    .role(Role::Status)
                    .child(format!(
                        "第 {} 次发布 · {} 项材料 · {}游戏目录",
                        result.number,
                        result.total,
                        if result.isolated { "独立" } else { "共享" }
                    )),
            );
            if let Some(path) = &result.path {
                let reason = match result.owned {
                    Some(true) => "启动器有这份材料的发布依据。",
                    Some(false) => "安装时发现已有相同文件，记下了路径和校验值。",
                    None => "这条路径没有收录。",
                };
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(quiet(path.clone(), cx))
                        .child(message("material-path-result", reason, false, cx))
                        .children(
                            result
                                .sha1
                                .as_ref()
                                .map(|sha| quiet(format!("SHA-1 {sha}"), cx)),
                        ),
                );
            }
            body = body
                .children(result.examples.iter().enumerate().map(|(ix, path)| {
                    let path = path.clone();
                    div().min_w_0().child(
                        Button::new(("material-example", ix))
                            .ghost()
                            .label(path.clone())
                            .accessibility_label(format!("查询 {path}"))
                            .tooltip(path.clone())
                            .min_w_0()
                            .max_w_full()
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.path.update(cx, |i, cx| i.set_value(path.clone(), w, cx));
                                s.query(path.clone(), cx);
                            })),
                    )
                }))
                .children(self.documents.clone());
        } else {
            body = body.child(message(
                "material-no-record",
                "这份游戏还没有受管发布记录。已有外部目录仍可照常使用。",
                false,
                cx,
            ));
        }
        surface(
            w,
            body,
            actions(cx).child(
                Button::new("close-material-origin")
                    .ghost()
                    .label("关闭")
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            ),
        )
    }
}
