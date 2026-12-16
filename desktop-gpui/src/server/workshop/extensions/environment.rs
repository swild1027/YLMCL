//! Read-only disk evidence and the operator's declaration are separate tools.
use super::*;
use serde::Serialize;
use ylmcl_contract::{
    EnvironmentSnapshot, FileAction, FileDifference, GroupPlan, compare_extension_snapshots,
};
mod rules;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;

const SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum DiskScope {
    ServerDiskNotClientRequirements,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ExtensionKind {
    Mod,
    Plugin,
}

#[derive(Deserialize, Serialize)]
struct PublicEntry {
    kind: ExtensionKind,
    ids: Vec<String>,
    sha1: String,
}

#[derive(Deserialize, Serialize)]
struct PublicEvidence {
    schema: u16,
    scope: DiskScope,
    components: Vec<(String, String)>,
    entries: Vec<PublicEntry>,
}

#[derive(Deserialize)]
struct Observation {
    observed: EnvironmentSnapshot,
    groups: GroupPlan,
    share: PublicEvidence,
}

#[derive(Clone)]
struct Evidence {
    raw: SharedString,
    lines: Arc<Vec<SharedString>>,
}

impl Evidence {
    fn json(value: &impl Serialize) -> Result<Self, String> {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        let lines = text
            .lines()
            .map(|line| SharedString::from(line.to_owned()))
            .collect();
        Ok(Self {
            raw: text.into(),
            lines: Arc::new(lines),
        })
    }

    fn show(
        &self,
        id: &'static str,
        caption: &'static str,
        hint: &'static str,
        w: &mut Window,
        cx: &mut App,
    ) {
        let evidence = self.clone();
        w.open_dialog(cx, move |dialog, _, cx| {
            let raw = evidence.raw.clone();
            dialog.centered().w(px(680.)).title(caption).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(quiet(hint, cx))
                    .child(path_rows(id, evidence.lines.clone(), 260.))
                    .child(
                        row()
                            .justify_end()
                            .child(
                                Button::new("close-env-evidence")
                                    .ghost()
                                    .label("关闭")
                                    .on_click(|_, w, cx| w.close_dialog(cx)),
                            )
                            .child(
                                Button::new("copy-env-evidence")
                                    .primary()
                                    .label("复制文本")
                                    .on_click(move |_, w, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            raw.to_string(),
                                        ));
                                        w.close_dialog(cx);
                                    }),
                            ),
                    ),
            )
        });
    }
}

struct Scan {
    observed: EnvironmentSnapshot,
    groups: GroupPlan,
    local: Evidence,
    share: Evidence,
}

impl Scan {
    fn read(b: &Binding) -> Result<Self, String> {
        let o: Observation = b.call("extensionEnvironment", json!({}))?;
        if o.share.schema != 1 {
            return Err("管理器返回了无法识别的公开摘要版本。".into());
        }
        Ok(Self {
            local: Evidence::json(&o.observed)?,
            share: Evidence::json(&o.share)?,
            observed: o.observed,
            groups: o.groups,
        })
    }
}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Files,
    Trials,
    Rules,
}

pub(super) struct Tools {
    b: Binding,
    mode: Mode,
    scan: Option<Arc<Scan>>,
    reading: bool,
    comparing: bool,
    expanded: Option<usize>,
    base: Entity<TextareaState>,
    candidate: Entity<TextareaState>,
    diff: Option<Arc<Vec<FileDifference>>>,
    error: Option<String>,
    rules: Option<Entity<rules::Rules>>,
    _subs: [Subscription; 2],
}

impl Tools {
    pub(super) fn new(b: Binding, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let base = cx.new(|cx| TextareaState::new(w, cx).rows(5));
        let candidate = cx.new(|cx| TextareaState::new(w, cx).rows(5));
        let subs = [&base, &candidate].map(|text| {
            cx.subscribe(text, |s, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    s.diff = None;
                    if s.scan.is_some() {
                        s.error = None;
                    }
                    cx.notify();
                }
            })
        });
        Self {
            b,
            mode: Mode::Files,
            scan: None,
            reading: false,
            comparing: false,
            expanded: None,
            base,
            candidate,
            diff: None,
            error: None,
            rules: None,
            _subs: subs,
        }
    }

    fn select(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        if mode == Mode::Rules {
            self.rules
                .get_or_insert_with(|| cx.new(|cx| rules::Rules::new(self.b.clone(), w, cx)));
        }
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.comparing {
            return;
        }
        self.reading = true;
        self.error = None;
        self.scan = None;
        self.diff = None;
        self.expanded = None;
        let b = self.b.clone();
        let work = b.rt.clone().spawn_blocking(move || Scan::read(&b));
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.reading = false;
                match result {
                    Ok(scan) => s.scan = Some(Arc::new(scan)),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.comparing {
            return;
        }
        let Some(scan) = self.scan.clone() else {
            return;
        };
        let base = self.base.read(cx).value();
        let candidate = self.candidate.read(cx).value();
        self.comparing = true;
        self.diff = None;
        self.error = None;
        let work = self
            .b
            .rt
            .spawn_blocking(move || compare(&base, &scan.observed, &candidate));
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.comparing = false;
                match result {
                    Ok(diffs) => s.diff = Some(Arc::new(diffs)),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn compare(
    base: &str,
    local: &EnvironmentSnapshot,
    candidate: &str,
) -> Result<Vec<FileDifference>, String> {
    fn parse(input: &str, label: &str) -> Result<Value, String> {
        if input.len() > SNAPSHOT_BYTES {
            return Err(format!("{label}超过 2 MiB。"));
        }
        serde_json::from_str(input).map_err(|e| format!("{label}不是有效的 JSON：{e}"))
    }
    let base = parse(base, "原版快照")?;
    let candidate = parse(candidate, "候选快照")?;
    let local = serde_json::to_value(local).map_err(|e| e.to_string())?;
    compare_extension_snapshots(&base, &local, &candidate).map_err(|e| e.message)
}

fn path_rows(id: &'static str, lines: Arc<Vec<SharedString>>, max: f32) -> impl IntoElement {
    let count = lines.len();
    uniform_list(id, count, move |range, _, _| {
        range
            .map(|ix| {
                div()
                    .h(px(22.))
                    .px_2()
                    .font_family("Consolas")
                    .text_size(px(12.))
                    .truncate()
                    .child(lines[ix].clone())
            })
            .collect::<Vec<_>>()
    })
    .h(px((count as f32 * 22.).min(max)))
    .w_full()
}

fn diff_label(action: FileAction) -> &'static str {
    match action {
        FileAction::AuthorAdded => "包新增",
        FileAction::AuthorChanged => "包修改",
        FileAction::AuthorRemoved => "包移除",
        FileAction::PlayerAdded => "服主新增",
        FileAction::PlayerChanged => "服主修改",
        FileAction::PlayerRemoved => "服主移除",
        FileAction::Conflict => "双方冲突",
        FileAction::Unknown => "依据不足",
    }
}

impl Tools {
    fn files(&self, scan: &Scan, cx: &Context<Self>) -> Div {
        let data = scan.local.clone();
        let share = scan.share.clone();
        let mut out = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                row()
                    .child(
                        Button::new("view-server-public-evidence")
                            .outline()
                            .label("查看公开摘要…")
                            .on_click(move |_, w, cx| {
                                share.show(
                                    "server-public-evidence-lines",
                                    "服主公开对照摘要",
                                    "只含组件、扩展标识和摘要，不含文件名；不是玩家必需清单。",
                                    w,
                                    cx,
                                )
                            }),
                    )
                    .child(
                        Button::new("view-server-local-evidence")
                            .outline()
                            .label("查看本机快照…")
                            .on_click(move |_, w, cx| {
                                data.show(
                                    "server-local-evidence-lines",
                                    "本机扩展快照",
                                    "含相对文件名和摘要。仅在确有需要时分享。",
                                    w,
                                    cx,
                                )
                            }),
                    ),
            )
            .child(title("三方文件比较"))
            .child(quiet(
                "粘贴原版与候选快照。结果比较文件内容，不判断核心或版本是否兼容。",
                cx,
            ));
        let field = |label: &'static str, state: &Entity<TextareaState>| {
            div()
                .min_w(rems(18.))
                .max_w_full()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .child(quiet(label, cx))
                .child(
                    Textarea::new(state)
                        .aria_label(label)
                        .disabled(self.comparing),
                )
        };
        out = out
            .child(
                row()
                    .items_start()
                    .child(field("原版快照", &self.base))
                    .child(field("候选快照", &self.candidate)),
            )
            .child(
                row().child(
                    Button::new("compare-server-environments")
                        .primary()
                        .label(if self.comparing {
                            "正在比较…"
                        } else {
                            "比较文件内容"
                        })
                        .disabled(
                            self.comparing
                                || self.base.read(cx).value().trim().is_empty()
                                || self.candidate.read(cx).value().trim().is_empty(),
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.compare(cx))),
                ),
            );
        if let Some(diffs) = &self.diff {
            let caption = if diffs.is_empty() {
                "没有需要处理的文件差异。".into()
            } else {
                format!("文件差异 · {} 项", diffs.len())
            };
            out = out.child(
                div()
                    .id("server-env-diff-status")
                    .role(Role::Status)
                    .aria_label(caption.clone())
                    .test_support()
                    .child(caption),
            );
            let diffs = diffs.clone();
            let count = diffs.len();
            if count > 0 {
                out = out.child(
                    uniform_list("server-environment-diff", count, move |range, _, cx| {
                        range
                            .map(|i| {
                                let diff = &diffs[i];
                                let color = if diff.action == FileAction::Conflict {
                                    cx.theme().danger
                                } else {
                                    cx.theme().muted_foreground
                                };
                                div()
                                    .h(px(33.))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .border_b_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        div()
                                            .min_w(rems(5.))
                                            .text_sm()
                                            .text_color(color)
                                            .child(diff_label(diff.action)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .child(diff.path.clone()),
                                    )
                            })
                            .collect::<Vec<_>>()
                    })
                    .h(px((33. * count as f32).min(329.)))
                    .w_full(),
                );
            }
        }
        out
    }

    fn groups(&self, scan: &Scan, cx: &Context<Self>) -> Div {
        let mut out = div().flex().flex_col().gap_3();
        if !scan.groups.unresolved.is_empty() {
            let lines = scan
                .groups
                .unresolved
                .iter()
                .cloned()
                .map(SharedString::from)
                .collect();
            return out
                .child(title("还有依赖需要先核对"))
                .child(quiet("依据不足时不生成排查分组。", cx))
                .child(path_rows(
                    "server-unresolved-dependencies",
                    Arc::new(lines),
                    200.,
                ));
        }
        if scan.groups.groups.is_empty() {
            return out.child(quiet("没有可分组的已启用扩展。", cx));
        }
        for (i, trial) in scan.groups.groups.iter().enumerate() {
            let expanded = self.expanded == Some(i);
            out = out.child(
                row().child(
                    Button::new(("show-server-trial-group", i))
                        .aria_expanded(expanded)
                        .icon(crate::ui::icon(if expanded {
                            gpui_kit::assets::IconName::ChevronDown
                        } else {
                            gpui_kit::assets::IconName::ChevronRight
                        }))
                        .outline()
                        .label(format!(
                            "{}测试组 {} · 保留 {} · 停用 {}",
                            if expanded { "收起" } else { "展开" },
                            i + 1,
                            trial.active.len(),
                            trial.disabled.len()
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.expanded = (!expanded).then_some(i);
                            cx.notify();
                        })),
                ),
            );
            if expanded {
                for (key, label, values) in [
                    ("server-trial-active", "在测试副本保留", &trial.active),
                    ("server-trial-disabled", "在测试副本停用", &trial.disabled),
                ] {
                    out = out.child(quiet(label, cx));
                    if values.is_empty() {
                        out = out.child(quiet("无", cx));
                    } else {
                        out = out.child(path_rows(
                            key,
                            Arc::new(values.iter().cloned().map(SharedString::from).collect()),
                            176.,
                        ));
                    }
                }
            }
        }
        out
    }
}

impl Render for Tools {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut routes = row();
        for (mode, id, label) in [
            (Mode::Files, "server-env-files", "文件对照"),
            (Mode::Trials, "server-env-trials", "副本排查"),
            (Mode::Rules, "server-env-rules", "入服声明"),
        ] {
            routes = routes.child(
                Button::new(id)
                    .ghost()
                    .label(label)
                    .when(self.mode == mode, |b| b.bg(cx.theme().accent))
                    .on_click(cx.listener(move |s, _, w, cx| s.select(mode, w, cx))),
            );
        }
        let mut out = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(quiet(self.b.caption.clone(), cx))
            .child(routes);
        if self.mode == Mode::Rules {
            return out.children(self.rules.clone());
        }
        out = out
            .child(quiet(
                if self.mode == Mode::Files {
                    "按磁盘上的已启用扩展对照。这不是玩家的必需 Mod 清单，也不会修改服务端。"
                } else {
                    "请在独立测试副本中验证建议；这里只分组，不会启停扩展或修改服务端。"
                },
                cx,
            ))
            .child(
                row().child(
                    Button::new("read-server-environment")
                        .outline()
                        .label(if self.reading {
                            "正在核对…"
                        } else if self.scan.is_some() {
                            "重新核对当前文件"
                        } else {
                            "核对当前文件"
                        })
                        .disabled(self.reading || self.comparing)
                        .on_click(cx.listener(|s, _, _, cx| s.read(cx))),
                ),
            );
        if let Some(e) = &self.error {
            out = out.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            );
        }
        if let Some(scan) = &self.scan {
            let count = format!("已核对 {} 个启用文件", scan.observed.files.len());
            out = out.child(
                div()
                    .id("server-env-scan-status")
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .test_support()
                    .child(count),
            );
            out = out.child(match self.mode {
                Mode::Files => self.files(scan, cx),
                Mode::Trials => self.groups(scan, cx),
                Mode::Rules => unreachable!(),
            });
        }
        out
    }
}
