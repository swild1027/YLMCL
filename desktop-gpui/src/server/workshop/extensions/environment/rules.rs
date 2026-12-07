use super::*;
use ylmcl_contract::player::{ServerRequirementDeclaration as Declaration, ServerRule};

struct Draft {
    saved: Vec<ServerRule>,
    rules: Vec<ServerRule>,
    published: Option<Evidence>,
    request: Option<String>,
}

impl Draft {
    fn from_record(record: Option<Declaration>) -> Result<Self, String> {
        let (saved, published) = match record {
            Some(record) => {
                record.validate().map_err(|e| e.message)?;
                let evidence = Evidence::json(&record)?;
                (record.requirements, Some(evidence))
            }
            None => (vec![], None),
        };
        Ok(Self {
            rules: saved.clone(),
            saved,
            published,
            request: None,
        })
    }
}

pub(super) struct Rules {
    b: Binding,
    draft: Option<Draft>,
    mod_id: Entity<InputState>,
    version: Entity<InputState>,
    hash: Entity<InputState>,
    busy: bool,
    notice: Option<Result<String, String>>,
    _subs: [Subscription; 3],
}

impl Rules {
    pub(super) fn new(b: Binding, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mod_id = cx.new(|cx| InputState::new(w, cx).placeholder("例如 sodium"));
        let version = cx.new(|cx| InputState::new(w, cx).placeholder("不限版本"));
        let hash = cx.new(|cx| InputState::new(w, cx).placeholder("不限文件内容"));
        let subs = [&mod_id, &version, &hash].map(|input| {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        });
        Self {
            b,
            draft: None,
            mod_id,
            version,
            hash,
            busy: false,
            notice: None,
            _subs: subs,
        }
    }

    fn clear_fields(&self, w: &mut Window, cx: &mut App) {
        for input in [&self.mod_id, &self.version, &self.hash] {
            input.update(cx, |i, cx| i.set_value("", w, cx));
        }
    }

    fn has_input(&self, cx: &App) -> bool {
        [&self.mod_id, &self.version, &self.hash]
            .iter()
            .any(|input| !input.read(cx).value().trim().is_empty())
    }

    fn load(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice = None;
        let b = self.b.clone();
        let window = w.window_handle();
        let task = b
            .rt
            .clone()
            .spawn_blocking(move || Draft::from_record(b.call("serverRequirements", json!({}))?));
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            if result.is_ok() {
                let _ = window.update(cx, |_, w, cx| {
                    view.update(cx, |s, cx| s.clear_fields(w, cx))
                });
            }
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(draft) => s.draft = Some(draft),
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        fn optional(text: &str) -> Option<String> {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        let entry = ServerRule {
            mod_id: self.mod_id.read(cx).value().trim().to_owned(),
            version: optional(&self.version.read(cx).value()),
            sha1: optional(&self.hash.read(cx).value()).map(|s| s.to_ascii_lowercase()),
        };
        if draft.rules.iter().any(|r| r.mod_id == entry.mod_id) {
            self.notice = Some(Err(
                "这项 Mod 已在声明里。需修改时先从草稿移除，再加入新条件。".into(),
            ));
        } else {
            draft.rules.push(entry);
            if let Err(e) = ServerRule::validate_all(&draft.rules) {
                draft.rules.pop();
                self.notice = Some(Err(format!(
                    "请核对 Mod 标识、版本和 40 位 SHA-1。{}",
                    e.message
                )));
            } else {
                draft.request = None;
                self.clear_fields(w, cx);
                self.notice = None;
            }
        }
        cx.notify();
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(draft) = &mut self.draft {
            draft.rules.retain(|r| r.mod_id != id);
            draft.request = None;
            self.notice = None;
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.has_input(cx) {
            return;
        }
        let Some(draft) = &mut self.draft else { return };
        let id = draft.request.get_or_insert_with(intent).clone();
        let args = json!({"requestId":id,"requirements":draft.rules,"expected":draft.saved});
        self.busy = true;
        self.notice = None;
        let b = self.b.clone();
        let task = b.rt.clone().spawn_blocking(move || {
            let record: Declaration = b.call("saveServerRequirements", args)?;
            Draft::from_record(Some(record))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(draft) => {
                        s.draft = Some(draft);
                        s.notice = Some(Ok("已保存。可以复制这份声明交给玩家核对。".into()));
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Rules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut out = div().flex().flex_col().gap_3().child(title("给玩家的必需 Mod 声明"))
            .child(quiet("只添加你确认客户端也需要的 Mod。扫描到的服务端文件、插件或仅客户端的扩展不会自动加入。", cx));
        let Some(draft) = &self.draft else {
            return out
                .child(
                    row().child(
                        Button::new("read-server-client-rules")
                            .outline()
                            .label(if self.busy {
                                "正在读取…"
                            } else {
                                "读取这台服的声明"
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
                    ),
                )
                .child(message(&self.notice, cx));
        };
        let dirty = draft.rules != draft.saved;
        let has_input = self.has_input(cx);
        let count = draft.rules.len();
        let summary = if dirty {
            format!("{count} 项 · 有未保存的改动")
        } else {
            format!("{count} 项必需 Mod")
        };
        out = out.child(
            div()
                .id("server-client-rule-status")
                .role(Role::Status)
                .aria_label(summary.clone())
                .test_support()
                .text_sm()
                .child(summary),
        );
        if count > 0 {
            out = out.child(
                uniform_list(
                    "server-client-required-mods",
                    count,
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| s.rule_rows(range, cx)),
                )
                .h(px((46.0_f32 * count as f32).min(292.0)))
                .w_full(),
            );
        }
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex_1()
                .min_w(rems(13.))
                .max_w_full()
                .flex()
                .flex_col()
                .gap_1()
                .child(quiet(label, cx))
                .child(Input::new(input).aria_label(label).disabled(self.busy))
        };
        out = out
            .child(
                row()
                    .items_start()
                    .child(field("Mod 标识", &self.mod_id))
                    .child(field("限定版本（可选）", &self.version))
                    .child(field("文件 SHA-1（可选）", &self.hash)),
            )
            .child(
                row().child(
                    Button::new("add-server-client-rule")
                        .outline()
                        .label("加入草稿")
                        .disabled(self.busy || self.mod_id.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|s, _, w, cx| s.add(w, cx))),
                ),
            );
        let mut actions = row()
            .child(
                Button::new("save-server-client-rules")
                    .primary()
                    .label(if self.busy {
                        "正在处理…"
                    } else {
                        "保存并生成声明"
                    })
                    .disabled(self.busy || has_input)
                    .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
            )
            .child(
                Button::new("reload-server-client-rules")
                    .ghost()
                    .label(if dirty || has_input {
                        "放弃草稿并重读"
                    } else {
                        "重新读取"
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
            );
        if let Some(evidence) = draft
            .published
            .clone()
            .filter(|_| !dirty && !has_input && !self.busy)
        {
            actions = actions.child(
                Button::new("view-server-client-declaration")
                    .outline()
                    .label("查看与复制已保存声明…")
                    .on_click(move |_, w, cx| {
                        evidence.show(
                            "server-client-declaration-lines",
                            "玩家必需 Mod 声明",
                            "玩家可在实例模组页的「核对入服声明」或旧版「对单」中粘贴这份声明。",
                            w,
                            cx,
                        )
                    }),
            );
        }
        if has_input {
            out = out.child(quiet("先将正在填写的一项加入草稿，再保存整份声明。", cx));
        }
        out.child(actions).child(message(&self.notice, cx))
    }
}

impl Rules {
    fn rule_rows(&self, range: std::ops::Range<usize>, cx: &Context<Self>) -> Vec<Div> {
        let Some(draft) = &self.draft else {
            return vec![];
        };
        range
            .filter_map(|index| draft.rules.get(index))
            .map(|rule| {
                let key = rule.mod_id.clone();
                let details = match &rule.sha1 {
                    Some(hash) => format!(
                        "{} · SHA-1 {hash}",
                        rule.version.as_deref().unwrap_or("不限版本")
                    ),
                    None => rule.version.as_deref().unwrap_or("不限版本").to_owned(),
                };
                row()
                    .h(px(46.))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(rule.mod_id.clone()))
                            .child(quiet(details, cx).truncate()),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "remove-server-client-rule-{key}"
                        )))
                        .ghost()
                        .label("移出草稿")
                        .accessibility_label(format!("从草稿移除 {key}"))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |s, _, _, cx| s.remove(&key, cx))),
                    )
            })
            .collect()
    }
}
