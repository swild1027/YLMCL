use super::*;
use gpui_kit::component::Icon;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use ylmcl_storage::{FileLease, write_atomic_blocking};

pub(super) struct Confirmation {
    root: PathBuf,
    saved: Option<CreateAndInstallRequest>,
    problem: Option<String>,
    pub(super) reading: bool,
}
impl Confirmation {
    pub fn new(data: PathBuf) -> Self {
        Self {
            root: data.join("native-desktop"),
            saved: None,
            problem: None,
            reading: false,
        }
    }
    pub fn visible(&self) -> bool {
        self.saved.is_some() || self.problem.is_some()
    }
}
fn read(root: &Path) -> Result<Option<CreateAndInstallRequest>, String> {
    match fs::read(root.join("install-confirmation.json")) {
        Ok(b) => {
            let r: CreateAndInstallRequest =
                serde_json::from_slice(&b).map_err(|e| format!("确认草稿无法读取：{e}"))?;
            r.validate().map_err(|e| e.message)?;
            Ok(Some(r))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
fn change(
    root: &Path,
    expected: Option<&CreateAndInstallRequest>,
    next: Option<&CreateAndInstallRequest>,
) -> Result<(), String> {
    let _lease = FileLease::acquire_exclusive(&root.join("install-confirmation.lock"))
        .map_err(|e| e.to_string())?;
    if read(root)?.as_ref() != expected {
        return Err("确认草稿已在另一窗口改变，请重新读取。".into());
    }
    let path = root.join("install-confirmation.json");
    if let Some(r) = next {
        write_atomic_blocking(path, &serde_json::to_vec(r).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    } else {
        fs::remove_file(path).map_err(|e| e.to_string())
    }
}
impl Catalog {
    pub(super) fn suggested(&self) -> String {
        let g = self.game.as_deref().unwrap_or("");
        if let Some((ix, v)) = &self.loader {
            format!("Minecraft {g} · {} {v}", LANES[*ix].1)
        } else {
            format!("Minecraft {g}")
        }
    }
    pub(super) fn read_pending(&mut self, cx: &mut Context<Self>) {
        if self.pending.reading || self.submitting {
            return;
        }
        self.pending.reading = true;
        let root = self.pending.root.clone();
        let j = self.runtime.spawn_blocking(move || read(&root));
        cx.spawn(async move |v, cx| {
            let r = j.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.pending.reading = false;
                match r {
                    Ok(p) => {
                        s.pending.saved = p;
                        s.pending.problem = None
                    }
                    Err(e) => s.pending.problem = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn install_confirmed(
        &mut self,
        resume: Option<CreateAndInstallRequest>,
        cx: &mut Context<Self>,
    ) {
        if self.submitting || self.pending.reading || self.pending.problem.is_some() {
            return;
        }
        let fresh = resume.is_none();
        let request = if let Some(r) = resume {
            r
        } else {
            if self.pending.saved.is_some() {
                return;
            }
            let Some(instance) = self.request(cx) else {
                return;
            };
            let path = self.java.read(cx).value();
            CreateAndInstallRequest {
                dedupe_key: uuid::Uuid::new_v4().simple().to_string(),
                instance,
                installer_java: (!path.trim().is_empty()).then(|| path.trim().into()),
                source_mode: None,
            }
        };
        let root = self.pending.root.clone();
        let svc = self.service.clone();
        self.submitting = true;
        self.note = None;
        let task = self.runtime.spawn_blocking(move || {
            request.validate().map_err(|e| e.message)?;
            if fresh {
                change(&root, None, Some(&request))?
            } else if read(&root)?.as_ref() != Some(&request) {
                return Err("待继续的确认记录已改变。".into());
            }
            let result = svc
                .create_and_install(request.clone())
                .map_err(|e| e.message)?;
            let cleanup = change(&root, Some(&request), None).err();
            Ok((result.instance_id, result.job_id, request.instance, cleanup))
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.submitting = false;
                match r {
                    Ok((id, job, plan, err)) => {
                        s.receipt = Some(Created {
                            id,
                            plan,
                            job: Some(job.clone()),
                        });
                        s.pending.problem = err;
                        s.pending.saved = None;
                        cx.emit(CatalogEvent::Changed);
                        cx.emit(CatalogEvent::Job(job))
                    }
                    Err(e) => {
                        s.note = Some(e);
                        s.read_pending(cx)
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn pending_panel(&self, cx: &Context<Self>) -> Div {
        let mut d = div()
            .bg(cx.theme().secondary)
            .rounded(px(8.))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child("待继续的安装");
        if let Some(e) = &self.pending.problem {
            return d.child(e.clone()).child(
                div().child(
                    Button::new("read-confirmation")
                        .outline()
                        .label("重新读取草稿")
                        .on_click(cx.listener(|s, _, _, cx| s.read_pending(cx))),
                ),
            );
        }
        if let Some(r) = &self.pending.saved {
            let recipe = r.clone();
            d = d
                .child(format!(
                    "{} · Minecraft {}　{}",
                    r.instance.name,
                    r.instance.version,
                    r.instance
                        .components
                        .iter()
                        .map(|c| format!("{} {}", c.id, c.version))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ))
                .child("继续使用同一份确认，不会另建相同实例。")
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("resume-confirmation")
                                .primary()
                                .label("继续安装")
                                .disabled(self.submitting)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.install_confirmed(Some(recipe.clone()), cx)
                                })),
                        )
                        .child(
                            Button::new("discard-confirmation")
                                .outline()
                                .label("开始新的安装")
                                .disabled(self.submitting)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    let Some(r) = s.pending.saved.clone() else {
                                        return;
                                    };
                                    s.submitting = true;
                                    let root = s.pending.root.clone();
                                    let j = s
                                        .runtime
                                        .spawn_blocking(move || change(&root, Some(&r), None));
                                    cx.spawn(async move |v, cx| {
                                        let r = j.await.map_err(|e| e.to_string()).and_then(|r| r);
                                        let _ = v.update(cx, |s, cx| {
                                            s.submitting = false;
                                            match r {
                                                Ok(()) => {
                                                    s.pending.saved = None;
                                                    s.note = None
                                                }
                                                Err(e) => s.pending.problem = Some(e),
                                            }
                                            cx.notify()
                                        });
                                    })
                                    .detach();
                                    cx.notify()
                                })),
                        ),
                )
        }
        d
    }
    pub(super) fn known_java(&mut self, cx: &mut Context<Self>) {
        let svc = self.service.clone();
        let j = self
            .runtime
            .spawn(async move { svc.java_inventory(false).await });
        cx.spawn(async move |v, cx| {
            let r = j
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.java_error = None;
                match r {
                    Ok(items) => {
                        s.runtimes = items
                            .runtimes
                            .iter()
                            .filter(|j| j.available)
                            .map(|j| {
                                Choice::new(
                                    j.path.to_string_lossy(),
                                    format!(
                                        "Java {} · {}",
                                        j.major.map_or_else(|| "?".into(), |i| i.to_string()),
                                        j.vendor.as_deref().unwrap_or("本机环境")
                                    ),
                                    j.path.to_string_lossy(),
                                )
                            })
                            .collect()
                    }
                    Err(e) => s.java_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn plan(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let request = self.request(cx);
        let same = self
            .receipt
            .as_ref()
            .filter(|item| Some(&item.plan) == request.as_ref());
        let mut d = div()
            .p(px(18.))
            .min_w_0()
            .rounded(px(15.))
            .bg(cx.theme().secondary)
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(img(self.blocks[5].clone()).size(px(36.)))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if same.is_some() {
                                        "已添加到游戏库"
                                    } else {
                                        "这次安装"
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} · {}",
                                        self.loader.as_ref().map_or_else(
                                            || "原版 · 不安装加载器".into(),
                                            |(i, v)| format!("{} · {v}", LANES[*i].1)
                                        ),
                                        self.game.as_deref().unwrap_or("")
                                    )),
                            ),
                    ),
            );
        if self.pending.visible() {
            return d.child(self.pending_panel(cx)).children(self.note.clone());
        }
        let busy = self.submitting;
        d = d
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3()
                    .child("游戏名称"),
            )
            .child(
                Input::new(&self.name)
                    .aria_label("实例名称（可选）")
                    .disabled(busy),
            )
            .child(
                self.advanced
                    .button("installer-options", "高级选项", w, cx)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.advanced.toggle(cx.reduce_motion());
                        if s.advanced.open() {
                            s.known_java(cx)
                        }
                        cx.notify()
                    })),
            );
        if self.advanced.open() {
            let mut options = vec![Choice::new("", "未指定安装器 Java", "按安装要求选择")];
            options.extend(self.runtimes.iter().cloned());
            let value = self.java.read(cx).value().to_string();
            picker::sync(&self.known, options, Some(&value), w, cx);
            d = d
                .child("安装器 Java（可选） · 已知环境")
                .child(
                    div().h(px(36.)).child(
                        Select::new(&self.known)
                            .accessibility_label("已知安装器 Java")
                            .placeholder("选择本机环境")
                            .disabled(busy),
                    ),
                )
                .children(self.java_error.clone())
                .child(
                    Input::new(&self.java)
                        .aria_label("安装器 Java 路径")
                        .disabled(busy),
                )
                .child(
                    div().child(
                        Button::new("pick-installer")
                            .outline()
                            .icon(Icon::from(assets::IconName::FolderOpen))
                            .label("浏览")
                            .disabled(busy)
                            .on_click(
                                cx.listener(|s, _, w, cx| choose_path(s.java.clone(), w, cx)),
                            ),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("仅供安装器使用，不改变实例启动时的 Java。"),
                );
        }
        let blocked = busy || self.pending.reading || request.is_none();
        if let Some(saved) = same {
            let id = saved.id.clone();
            let tracking = saved.job.is_some();
            d = d
                .child(
                    Button::new(if tracking {
                        "open-created-job"
                    } else {
                        "create-install"
                    })
                    .primary()
                    .h(px(42.))
                    .icon(Icon::from(assets::IconName::Download))
                    .label(if busy {
                        "正在提交…"
                    } else if tracking {
                        "查看下载任务"
                    } else {
                        "安装这份游戏"
                    })
                    .disabled(blocked)
                    .on_click(cx.listener(|s, _, _, cx| s.submit(true, cx))),
                )
                .child(
                    crate::ui::row()
                        .gap_2()
                        .justify_between()
                        .child(
                            Button::new("open-created")
                                .ghost()
                                .label("在首页查看")
                                .disabled(busy)
                                .tooltip("临时切换到这份游戏。实际启动后才会记住它。")
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(CatalogEvent::Open(id.clone()))
                                })),
                        )
                        .child(
                            Button::new("create-another")
                                .ghost()
                                .label("另建一份")
                                .disabled(busy)
                                .tooltip("保留这份游戏，用相同的设置准备另一份。确认后才会创建。")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if s.submitting {
                                        return;
                                    }
                                    s.receipt = None;
                                    s.note = None;
                                    let f = s.name.read(cx).focus_handle(cx);
                                    w.defer(cx, move |w, cx| f.focus(w, cx));
                                    cx.notify()
                                })),
                        ),
                );
        } else {
            let changed = self.receipt.is_some();
            if changed && let Some(saved) = &self.receipt {
                d = d.child(crate::ui::note(
                    format!(
                        "选项已变更。继续将另建一份，保留原来的「{}」。",
                        saved.plan.name
                    ),
                    cx,
                ))
            }
            d = d
                .child(
                    Button::new("create-install")
                        .primary()
                        .h(px(42.))
                        .icon(Icon::from(assets::IconName::Download))
                        .label(if busy {
                            "正在提交…"
                        } else if changed {
                            "另建并安装"
                        } else {
                            "创建并安装"
                        })
                        .disabled(blocked)
                        .on_click(cx.listener(|s, _, _, cx| s.submit(true, cx))),
                )
                .child(
                    Button::new("only-create")
                        .ghost()
                        .label(if changed {
                            "另建一份，稍后安装"
                        } else {
                            "仅创建，稍后安装"
                        })
                        .tooltip("先将名称和版本保存到游戏库，不下载游戏。可在这里或首页继续安装。")
                        .disabled(blocked)
                        .on_click(cx.listener(|s, _, _, cx| s.submit(false, cx))),
                );
        }
        d.children(
            self.note
                .clone()
                .map(|note| crate::ui::message(note, true, cx)),
        )
    }
}
pub(crate) fn choose_path<T: 'static>(field: Entity<InputState>, w: &Window, cx: &mut Context<T>) {
    let win = w.window_handle();
    let p = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("选择 Java 可执行文件".into()),
    });
    cx.spawn(async move |_, cx| {
        if let Ok(Ok(Some(paths))) = p.await
            && let Some(path) = paths.into_iter().next()
        {
            let _ = win.update(cx, |_, w, cx| {
                field.update(cx, |s, cx| {
                    s.set_value(path.to_string_lossy().into_owned(), w, cx)
                })
            });
        }
    })
    .detach()
}

#[cfg(test)]
mod tests {
    use super::{CreateAndInstallRequest, CreateInstanceRequest, change, fs, read};
    #[test]
    fn confirmation_is_recoverable_and_does_not_replace_another_window_or_bad_data() {
        let root = tempfile::tempdir().unwrap();
        let a = CreateAndInstallRequest {
            dedupe_key: "first".into(),
            instance: CreateInstanceRequest::new("测试", "1.21.1"),
            installer_java: Some("installer-only".into()),
            source_mode: None,
        };
        let mut b = a.clone();
        b.dedupe_key = "second".into();
        change(root.path(), None, Some(&a)).unwrap();
        assert_eq!(read(root.path()).unwrap(), Some(a.clone()));
        assert!(change(root.path(), None, Some(&b)).is_err());
        assert!(change(root.path(), Some(&b), None).is_err());
        change(root.path(), Some(&a), None).unwrap();
        let file = root.path().join("install-confirmation.json");
        fs::write(&file, b"broken").unwrap();
        assert!(change(root.path(), None, Some(&b)).is_err());
        assert_eq!(fs::read(file).unwrap(), b"broken");
    }
}
