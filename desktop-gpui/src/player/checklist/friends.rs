use super::*;
use gpui_kit::prelude::FluentBuilder as _;
use std::{fs, io::Read};
use ylmcl_contract::{ChecklistComparison, PlayChecklist};

const MAX_CHECKLIST_BYTES: u64 = 2 * 1024 * 1024;

struct Snapshot {
    list: PlayChecklist,
    json: String,
}

struct Evidence(Vec<String>);

struct Compared {
    friend: String,
    result: Arc<ChecklistComparison>,
}

#[derive(Clone, Copy)]
enum Busy {
    Observe,
    PickPeer,
    Compare,
    PickOutput,
    Write,
}

pub(super) struct Friends {
    target: Target,
    snapshot: Option<Arc<Snapshot>>,
    pub(super) incoming: Option<PathBuf>,
    comparison: Option<Compared>,
    busy: Option<Busy>,
    error: Option<String>,
    notice: Option<String>,
    show_evidence: bool,
    evidence: Option<Arc<Evidence>>,
    reading_evidence: bool,
}

impl Friends {
    pub(super) fn new(target: Target, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            target,
            snapshot: None,
            incoming: None,
            comparison: None,
            busy: None,
            error: None,
            notice: None,
            show_evidence: false,
            evidence: None,
            reading_evidence: false,
        };
        view.observe(cx);
        view
    }

    pub(super) fn saving(&self) -> bool {
        matches!(self.busy, Some(Busy::PickOutput | Busy::Write))
    }

    fn observe(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(Busy::Observe);
        self.notice = None;
        self.error = None;
        self.snapshot = None;
        self.comparison = None;
        self.evidence = None;
        self.reading_evidence = false;
        self.show_evidence = false;
        let t = self.target.clone();
        let work = t.files.clone().run(move || {
            let list = t.service.play_checklist(&t.id).map_err(|e| e.message)?;
            // Use the same compact interchange text for comparing and saving.
            // Formatting a preview must not push a valid file over the limit.
            let json = serde_json::to_string(&list).map_err(|e| e.to_string())?;
            Ok::<_, String>(Snapshot { list, json })
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(snapshot) => {
                        s.snapshot = Some(Arc::new(snapshot));
                        if let Some(path) = s.incoming.take() {
                            s.choose_from(Some(path), cx);
                        }
                    }
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_evidence(&mut self, cx: &mut Context<Self>) {
        self.show_evidence = !self.show_evidence;
        cx.notify();
        if !self.show_evidence || self.evidence.is_some() || self.reading_evidence {
            return;
        }
        let Some(current) = self.snapshot.clone() else {
            return;
        };
        self.reading_evidence = true;
        let snapshot = current.clone();
        let work = self.target.files.run(move || {
            serde_json::to_string_pretty(&snapshot.list)
                .map(|s| Evidence(s.lines().map(str::to_owned).collect()))
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if !s
                    .snapshot
                    .as_ref()
                    .is_some_and(|loaded| Arc::ptr_eq(loaded, &current))
                {
                    return;
                }
                s.reading_evidence = false;
                match result {
                    Ok(evidence) => s.evidence = Some(Arc::new(evidence)),
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_friend(&mut self, cx: &mut Context<Self>) {
        self.choose_from(None, cx)
    }
    fn choose_from(&mut self, source: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(local) = self.snapshot.clone() else {
            return;
        };
        let picker = crate::intake::select(
            cx,
            source,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择朋友的对单清单".into()),
            },
        );
        self.busy = Some(Busy::PickPeer);
        self.error = None;
        self.notice = None;
        let files = self.target.files.clone();
        cx.spawn(async move |view, cx| {
            let pick = picker.await;
            let result = match pick {
                Ok(paths) => match paths.and_then(|mut paths| paths.pop()) {
                    Some(path) => {
                        if view
                            .update(cx, |s, cx| {
                                s.busy = Some(Busy::Compare);
                                s.comparison = None;
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                        files
                            .run(move || compare_file(&local, &path))
                            .await
                            .and_then(|r| r)
                            .map(Some)
                    }
                    None => Ok(None),
                },
                Err(error) => Err(error),
            };
            let _ = view.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(Some(comparison)) => s.comparison = Some(comparison),
                    Ok(None) => {}
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let picker = cx.prompt_for_new_path(&self.target.directory, Some("Minecraft-对单.json"));
        self.busy = Some(Busy::PickOutput);
        self.error = None;
        self.notice = None;
        let files = self.target.files.clone();
        cx.spawn(async move |view, cx| {
            let pick = picker
                .await
                .map_err(|_| "保存选择器已关闭。".to_owned())
                .and_then(|v| v.map_err(|e| e.to_string()));
            let result = match pick {
                Ok(Some(path)) => {
                    if view
                        .update(cx, |s, cx| {
                            s.busy = Some(Busy::Write);
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                    files
                        .run(move || {
                            AppService::export_play_checklist(
                                &snapshot.json,
                                &output_path(path, "json"),
                            )
                            .map_err(|e| e.message)
                        })
                        .await
                        .and_then(|r| r)
                        .map(|_| true)
                }
                Ok(None) => Ok(false),
                Err(error) => Err(error),
            };
            let _ = view.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(true) => s.notice = Some("清单已保存。可以把这个文件交给朋友对比。".into()),
                    Ok(false) => {}
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn compare_file(local: &Snapshot, path: &Path) -> Result<Compared, String> {
    let file = fs::File::open(path).map_err(|error| format!("无法打开对单文件：{error}"))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("请选择对单清单文件。".into());
    }
    if metadata.len() > MAX_CHECKLIST_BYTES {
        return Err("清单超过 2 MiB，请选择对单文件。".into());
    }
    let mut other = Vec::new();
    file.take(MAX_CHECKLIST_BYTES + 1)
        .read_to_end(&mut other)
        .map_err(|error| format!("无法读取对单文件：{error}"))?;
    if other.len() as u64 > MAX_CHECKLIST_BYTES {
        return Err("清单超过 2 MiB，请选择对单文件。".into());
    }
    let text = std::str::from_utf8(&other).map_err(|_| "清单不是 UTF-8 文本。")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let result = AppService::compare_play_checklists(&local.json, text).map_err(|e| e.message)?;
    Ok(Compared {
        friend: file_label(path),
        result: Arc::new(result),
    })
}

impl Render for Friends {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = div().flex().flex_col().gap_3().child(small(
            "比较启用的 Mod 和版本信息，不核对配置、存档或实际进服结果。",
            cx,
        ));
        let blocked = self.busy.is_some();
        let Some(snapshot) = self.snapshot.as_ref() else {
            return d
                .children(
                    self.error
                        .clone()
                        .map(|error| status("checklist-friends-error", error, true, cx)),
                )
                .child(
                    actions().child(
                        Button::new("checklist-reload")
                            .outline()
                            .label(if blocked {
                                "正在读取启用的 Mod…"
                            } else {
                                "重新读取"
                            })
                            .disabled(blocked)
                            .on_click(cx.listener(|s, _, _, cx| s.observe(cx))),
                    ),
                );
        };
        let list = &snapshot.list;
        let known =
            list.mods.iter().filter(|m| m.sha1.is_some()).count() + list.fingerprint_only.len();
        let loaders = if list.loaders.is_empty() {
            if list.declared_vanilla {
                "登记为原版".into()
            } else {
                "未记录加载器".into()
            }
        } else {
            list.loaders
                .iter()
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join("、")
        };
        d = d.child(status(
            "checklist-local-summary",
            format!(
                "Minecraft {} · {loaders} · {known} 个可直接比对的文件",
                list.game.as_deref().unwrap_or("版本待确认")
            ),
            false,
            cx,
        ));
        if list.unknown_files > 0 || list.unknown_components > 0 {
            d = d.child(small(
                format!(
                    "{} 处文件或目录未读到，{} 项组件未识别；其余项目仍会对照。",
                    list.unknown_files, list.unknown_components
                ),
                cx,
            ));
        }
        if !list.fingerprint_only.is_empty() {
            d = d.child(small(
                format!(
                    "{} 个文件没有可用的 Mod 标识，仍按内容比对。",
                    list.fingerprint_only.len()
                ),
                cx,
            ));
        }
        d = d.child(
            actions()
                .child(
                    Button::new("save-my-checklist")
                        .outline()
                        .label(if self.saving() {
                            "正在保存…"
                        } else {
                            "保存我的清单…"
                        })
                        .disabled(blocked)
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                )
                .child(
                    Button::new("choose-friend-checklist")
                        .primary()
                        .label(if matches!(self.busy, Some(Busy::Compare)) {
                            "正在比较…"
                        } else {
                            "选择朋友的清单…"
                        })
                        .disabled(blocked)
                        .on_click(cx.listener(|s, _, _, cx| s.choose_friend(cx))),
                )
                .child(
                    Button::new("checklist-reload")
                        .ghost()
                        .label("重新读取本机清单")
                        .disabled(blocked)
                        .on_click(cx.listener(|s, _, _, cx| s.observe(cx))),
                ),
        );
        if let Some(Compared { friend, result }) = &self.comparison {
            let conclusion = if !result.differences.is_empty() {
                "发现需要核对的差异"
            } else if !result.unknown.is_empty() {
                "还有项目无法确定"
            } else if !result.client_only.is_empty() {
                "只有客户端专用 Mod 不同"
            } else {
                "在已核对的范围内未发现差异"
            };
            d = d
                .child(status(
                    "friend-checklist-result",
                    format!(
                        "{conclusion} · {friend} · {} 个文件内容一致",
                        result.matching_files
                    ),
                    false,
                    cx,
                ))
                .children(lines(
                    "friend-actual-differences",
                    format!("需要一起核对 · {}", result.differences.len()),
                    result.clone(),
                    |v| &v.differences,
                    cx,
                ))
                .children(lines(
                    "friend-client-only",
                    format!("作者声明为客户端专用 · {}", result.client_only.len()),
                    result.clone(),
                    |v| &v.client_only,
                    cx,
                ))
                .children(lines(
                    "friend-unknown",
                    format!("还缺少依据 · {}", result.unknown.len()),
                    result.clone(),
                    |v| &v.unknown,
                    cx,
                ));
        }
        d = d.child(
            actions().child(
                Button::new("show-checklist-evidence")
                    .ghost()
                    .label(if self.show_evidence {
                        "收起分享内容"
                    } else {
                        "查看会分享哪些信息"
                    })
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_evidence(cx))),
            ),
        );
        if self.show_evidence {
            let text = snapshot.clone();
            d = d.child(small("包含版本、加载器、文件名、Mod 标识和校验信息，不包含本机目录、文件本体或存档。", cx))
                .children(self.evidence.clone().and_then(|evidence| lines("my-checklist-preview", "本机对单 JSON".into(), evidence, |v| &v.0, cx)))
                .when(self.reading_evidence, |d| d.child(small("正在展开清单…", cx)))
                .child(actions().child(Button::new("copy-local-checklist-text").ghost()
                    .label("复制清单文本").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.json.clone()));
                    })));
        }
        d.children(
            self.error
                .clone()
                .map(|error| status("checklist-friends-error", error, true, cx)),
        )
        .children(
            self.notice
                .clone()
                .map(|notice| status("checklist-saved", notice, false, cx)),
        )
    }
}
