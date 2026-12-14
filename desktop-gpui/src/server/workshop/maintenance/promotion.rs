use super::*;
use gpui_kit::component::WindowExt;

#[derive(Clone, PartialEq, Eq)]
struct Destination {
    id: String,
    name: String,
    directory: String,
}

#[derive(Deserialize)]
struct DraftHead {
    revision: String,
}

#[derive(Clone)]
struct Review {
    to: Destination,
    target: String,
    revision: String,
    request_id: String,
    generation: u64,
}

pub(super) struct Promotion {
    path: Entity<InputState>,
    checking: bool,
    message: Option<Result<String, String>>,
    staged: Option<Destination>,
}

impl Promotion {
    pub(super) fn new(path: Entity<InputState>) -> Self {
        Self {
            path,
            checking: false,
            message: None,
            staged: None,
        }
    }
}

fn plugin_target(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("plugins/") else {
        return false;
    };
    if rest.split('/').any(|p| {
        p.is_empty()
            || p.starts_with('.')
            || p.ends_with(['.', ' '])
            || p.chars()
                .any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
    }) {
        return false;
    }
    let nested = rest.contains('/');
    match rest.rsplit_once('.').map(|(_, ext)| ext) {
        Some(ext) if ext.eq_ignore_ascii_case("jar") => !nested,
        Some("yaml" | "yml" | "json" | "toml" | "properties" | "conf") => nested,
        _ => false,
    }
}

impl Plan {
    fn trial_source(&self, cx: &App) -> Option<String> {
        let owner = self.owner.upgrade()?;
        let info = owner.read(cx).details.as_ref()?;
        info.lineage.as_ref()?["source"].as_str().map(str::to_owned)
    }

    fn promotion_destination(&self, cx: &App) -> Option<Destination> {
        if !self.is_current(cx) {
            return None;
        }
        let source = self.trial_source(cx)?;
        if source == self.b.id {
            return None;
        }
        let owner = self.owner.upgrade()?;
        owner
            .read(cx)
            .rows
            .iter()
            .find(|row| row.id == source && row.provider.is_none())
            .map(|r| Destination {
                id: r.id.clone(),
                name: r.name.clone(),
                directory: crate::server::display_path(&r.root).to_owned(),
            })
    }

    fn promotion_binding(&self, to: &Destination) -> Binding {
        Binding::new(
            self.b.data.clone(),
            to.id.clone(),
            to.name.clone(),
            self.b.rt.clone(),
        )
    }

    pub(super) fn promotion_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.trial_source(cx)?;
        let view = plan_card(cx).child(title("把验证过的改动带回正式服"));
        let Some(to) = self.promotion_destination(cx) else {
            return Some(view.child(quiet("找不到建立此副本的本机正式服，无法提交。", cx)));
        };
        let locked = self.busy || self.writing || self.promotion.checking;
        let staged = self.promotion.staged.as_ref() == Some(&to);
        Some(
            view.child(quiet(
                format!(
                    "只把一个插件或它的配置加入「{}」的维护草稿，不会修改正式服文件或启停服务器。",
                    to.name
                ),
                cx,
            ))
            .child(div().text_sm().child("副本中的文件（相对服务器目录）"))
            .child(
                row()
                    .child(
                        div().w(px(360.)).max_w_full().child(
                            Input::new(&self.promotion.path)
                                .aria_label("副本中的插件或配置路径")
                                .disabled(locked),
                        ),
                    )
                    .child(
                        Button::new("review-trial-promotion")
                            .outline()
                            .label(if self.promotion.checking {
                                "正在核对…"
                            } else {
                                "核对正式服草稿…"
                            })
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, w, cx| s.prepare_promotion(w, cx))),
                    ),
            )
            .when(self.promotion.message.is_some(), |view| {
                view.child(message(&self.promotion.message, cx))
            })
            .when(staged, |view| {
                view.child(
                    row().child(
                        Button::new("goto-promoted-server")
                            .ghost()
                            .label("打开正式服")
                            .on_click(cx.listener(|s, _, _, cx| {
                                let Some(to) = s.promotion_destination(cx) else {
                                    return;
                                };
                                let owner = s.owner.clone();
                                cx.defer(move |cx| {
                                    let _ = owner.update(cx, |ws, cx| ws.open_server(to.id, cx));
                                });
                            })),
                    ),
                )
            }),
        )
    }

    fn prepare_promotion(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.busy || self.writing || self.promotion.checking {
            return;
        }
        let Some(to) = self.promotion_destination(cx) else {
            return;
        };
        let target = self.promotion.path.read(cx).value().trim().to_owned();
        if !plugin_target(&target) {
            self.promotion.message = Some(Err("请填 plugins/ 下的插件 JAR，或 plugins/插件名/ 下的配置文件；不能提交世界或整服设置。".into()));
            cx.notify();
            return;
        }
        self.promotion.checking = true;
        self.promotion.message = None;
        self.promotion.staged = None;
        let generation = self.generation;
        let win = w.window_handle();
        let b = self.promotion_binding(&to);
        cx.spawn(async move |view, cx| {
            let result = b.get::<DraftHead>("promotionDraft", json!({})).await;
            let _ = win.update(cx, |_, w, cx| view.update(cx, |s, cx| {
                s.promotion.checking = false;
                cx.notify();
                if generation != s.generation || s.promotion_destination(cx).as_ref() != Some(&to) {
                    return;
                }
                match result {
                    Ok(head) => s.confirm_promotion(Review {
                        to, target, generation, revision: head.revision, request_id: intent(),
                    }, w, cx),
                    Err(e) => s.promotion.message = Some(Err(format!("无法核对正式服草稿：{e}。若套件不支持此操作，请更新已签名的服主套件。"))),
                }
            }));
        }).detach();
        cx.notify();
    }

    fn confirm_promotion(&self, review: Review, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let origin = self.b.caption.clone();
        w.open_dialog(cx, move |dlg, _, cx| {
            let owner = owner.clone();
            let submit = review.clone();
            dlg.centered()
                .w(px(520.))
                .title("加入正式服的维护草稿？")
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(quiet(format!("测试副本 · {origin}"), cx))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("正式服 · {}", review.to.name)),
                        )
                        .child(quiet(review.to.directory.clone(), cx))
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_sm()
                                .child(review.target.clone()),
                        )
                        .child(quiet(
                            "只加入所选文件的草稿。正式服不会停服或写入游戏文件，客户端关联和入服声明也不会随之改变。",
                            cx,
                        ))
                        .child(
                            row()
                                .justify_end()
                                .child(
                                    Button::new("cancel-trial-promotion")
                                        .outline()
                                        .label("取消")
                                        .on_click(|_, w, cx| w.close_dialog(cx)),
                                )
                                .child(
                                    Button::new("confirm-trial-promotion")
                                        .primary()
                                        .label("加入维护草稿")
                                        .on_click(move |_, w, cx| {
                                            let _ = owner.update(cx, |s, cx| {
                                                s.stage_promotion(submit.clone(), cx)
                                            });
                                            w.close_dialog(cx);
                                        }),
                                ),
                        ),
                )
        });
    }

    fn stage_promotion(&mut self, review: Review, cx: &mut Context<Self>) {
        if !self.is_current(cx) {
            return;
        }
        if self.writing
            || self.busy
            || review.generation != self.generation
            || self.promotion_destination(cx).as_ref() != Some(&review.to)
            || self.promotion.path.read(cx).value().trim() != review.target
        {
            self.promotion.message = Some(Err("确认条件已经变化，请重新核对。".into()));
            cx.notify();
            return;
        }
        self.writing = true;
        self.generation += 1;
        self.approval = None;
        self.promotion.message = Some(Ok("正在等待正式服的草稿回执…".into()));
        let b = self.promotion_binding(&review.to);
        let args = json!({"cloneId": self.b.id, "target": review.target,
            "draftRevision": review.revision, "requestId": review.request_id});
        cx.spawn(async move |view, cx| {
            let result = b.get::<Value>("promote", args).await;
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                s.promotion.message = Some(result.map(|_| {
                    let note =
                        format!("{} 已加入「{}」的维护草稿。", review.target, review.to.name);
                    s.promotion.staged = Some(review.to);
                    note
                }));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(all(test, windows))]
mod signed_fixture {
    use crate::server::request;
    use serde_json::json;
    use std::{fs, path::PathBuf};

    #[test]
    #[ignore = "requires a local Windows QA package signed with this build's test key"]
    fn prepare_trial_promotion_fixture() {
        let scratch = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_ROOT").unwrap());
        let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
        let fixture = tempfile::tempdir_in(scratch).unwrap();
        let data = fixture.path().join("profile");
        let live = fixture.path().join("河湾正式服");
        let trial = fixture.path().join("河湾试恢复");
        let rel = "plugins/Trial/config.yml";
        fs::create_dir_all(live.join("plugins/Trial")).unwrap();
        fs::write(
            live.join("server.properties"),
            "server-port=25565\nlevel-name=qa-only\n",
        )
        .unwrap();
        fs::write(live.join(rel), "colour: green\n").unwrap();
        ylmcl_desktop_host::suite_install::install(&data, &package).unwrap();
        let row = request(&data, json!({"op":"register", "root":live})).unwrap();
        let id = &row["id"];
        let backup = request(
            &data,
            json!({"op":"backup", "id":id, "requestId":super::intent()}),
        )
        .unwrap();
        let clone = request(
            &data,
            json!({"op":"clone", "id":id, "backupId":backup["id"],
            "destination":trial, "requestId":super::intent()}),
        )
        .unwrap();
        fs::write(trial.join(rel), "colour: blue\n").unwrap();
        ylmcl_storage::write_atomic_blocking(
            data.join("native-desktop/operator-selection.json"),
            &serde_json::to_vec(&clone["id"]).unwrap(),
        )
        .unwrap();
        println!("QA_DATA={}", data.display());
        println!("QA_LIVE={}", live.display());
        println!("QA_LIVE_ID={}", id.as_str().unwrap());
        let _ = fixture.keep();
    }
}
