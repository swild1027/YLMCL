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
    role: &'static str,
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
                name: r.caption(),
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
        let view=plan_card(cx)
            .child(crate::ui::row().child(title("带回原服务器"))
            .child(crate::ui::explain("promote-file","带回原服务器",
                    "将一个插件或配置文件加入原服务器的维护草稿。",
                    "只读取测试副本里已经保存的文件，未执行的草稿不会随之提交。世界、端口、客户端关联和入服声明保持原样。",cx)));
        let Some(to) = self.promotion_destination(cx) else {
            return Some(view.child(quiet("原服务器不在本机清单中，无法提交。", cx)));
        };
        let locked = self.busy || self.writing || self.promotion.checking;
        let staged = self.promotion.staged.as_ref() == Some(&to);
        Some(
            view.child(
                crate::ui::row()
                    .flex_wrap()
                    .child(crate::ui::tag("测试副本", cx.theme().primary))
                    .child(div().text_sm().truncate().child(self.b.caption.clone()))
                    .child(
                        crate::ui::icon(gpui_kit::assets::IconName::ArrowRight)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(crate::ui::tag("维护草稿", cx.theme().muted_foreground))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(to.name.clone()),
                    ),
            )
            .child(quiet(
                "测试副本停服后，填入已保存的插件或配置路径。加入草稿不会改写原服务器文件。",
                cx,
            ))
            .child(
                row()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.promotion.path)
                                .id("trial-promotion-path")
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
                                "核对并预览…"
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
                            .outline()
                            .label("查看这份维护草稿")
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, _, cx| {
                                let Some(to) = s.promotion_destination(cx) else {
                                    return;
                                };
                                let owner = s.owner.clone();
                                cx.defer(move |cx| {
                                    let _ = owner
                                        .update(cx, |ws, cx| ws.open_promoted_draft(to.id, cx));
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
            // A copy can itself be the source of another test. Do not
            // infer a production target from its directory name.
            let role=match b.clone().get::<Option<Value>>("lineage",json!({})).await{
                Ok(Some(_))=>"上级测试副本",
                Ok(None)=>"正式服",
                Err(_)=>"原服务器",
            };
            let result = b.get::<DraftHead>("promotionDraft", json!({})).await;
            let _ = win.update(cx, |_, w, cx| view.update(cx, |s, cx| {
                s.promotion.checking = false;
                cx.notify();
                if generation != s.generation || s.promotion_destination(cx).as_ref() != Some(&to) {
                    return;
                }
                match result {
                    Ok(head) => s.confirm_promotion(Review {
                        role, to, target, generation, revision: head.revision, request_id: intent(),
                    }, w, cx),
                    Err(e) => s.promotion.message = Some(Err(format!("无法核对原服务器的草稿。{e}。若套件不支持此操作，请更新已签名的服主套件。"))),
                }
            }));
        }).detach();
        cx.notify();
    }

    fn confirm_promotion(&self, review: Review, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let origin = self.b.caption.clone();
        w.open_dialog(cx, move |dlg, w, cx| {
            let owner = owner.clone();
            let submit = review.clone();
            dlg.centered()
                .w((w.viewport_size().width-px(36.)).min(px(574.)))
                .title(format!("将文件加入{}的维护草稿？",review.role))
                .child(
                    crate::ui::column().gap_3()
                        .child(crate::ui::row()
                            .child(crate::ui::tag("来自测试副本",cx.theme().primary))
                            .child(div().min_w_0().truncate().child(origin.clone())))
                        .child(crate::ui::panel(cx).p_3().gap_1()
                            .child(quiet("副本中已保存的文件",cx))
                            .child(div().id("promotion-file").max_h(px(82.)).overflow_y_scroll()
                                .font_family("Consolas").text_sm().child(review.target.clone())))
                        .child(crate::ui::row()
                            .child(crate::ui::tag(review.role,cx.theme().muted_foreground))
                            .child(div().font_weight(FontWeight::SEMIBOLD).min_w_0().truncate().child(review.to.name.clone())))
                        .child(div().id("promotion-target").max_h(px(76.)).overflow_y_scroll()
                            .text_sm().text_color(cx.theme().muted_foreground).child(review.to.directory.clone()))
                        .child(div().text_sm().line_height(px(22.)).child(
                            "本次只加入一项草稿。服务器保持当前状态，文件、客户端关联和入服声明不变。"))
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
        self.promotion.message = Some(Ok("正在等待维护草稿回执…".into()));
        let b = self.promotion_binding(&review.to);
        let args = json!({"cloneId": self.b.id, "target": review.target,
            "draftRevision": review.revision, "requestId": review.request_id});
        cx.spawn(async move |view, cx| {
            let result = b.get::<Value>("promote", args).await;
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                s.promotion.message = Some(result.map(|_| {
                    let note = format!(
                        "{} 已加入「{}」的草稿。服务器文件尚未改变。",
                        review.target, review.to.name
                    );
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
