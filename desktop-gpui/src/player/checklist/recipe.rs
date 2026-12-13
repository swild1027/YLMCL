use super::*;
use gpui_kit::component::checkbox::Checkbox;
use std::collections::BTreeSet;
use ylmcl_contract::player::EnvironmentRecipe;

struct Offer {
    downloads: Vec<String>,
    sizes: Vec<u64>,
    manual: Vec<String>,
    unreadable: usize,
    token: String,
}

impl Offer {
    fn from_recipe(reply: EnvironmentRecipe) -> Result<Self, String> {
        let downloads = reply.index["files"]
            .as_array()
            .ok_or("无法读取公开下载条目。")?
            .iter()
            .map(|row| {
                row["path"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("公开下载条目缺少文件名。")
            })
            .collect::<Result<_, _>>()?;
        let sizes = reply.index["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["fileSize"].as_u64().unwrap_or(0))
            .collect();
        let manual = reply
            .manual
            .iter()
            .map(|item| {
                let name = item["mod_id"].as_str().unwrap_or("未识别的 Mod");
                match item["sha1"].as_str() {
                    Some(hash) => format!("{name} · SHA-1 {hash}"),
                    None => format!("{name} · 未能读取文件指纹"),
                }
            })
            .collect();
        Ok(Self {
            downloads,
            sizes,
            manual,
            unreadable: reply.unreadable,
            token: reply.token,
        })
    }
}

#[derive(Clone, Copy)]
enum Busy {
    Resolve,
    PickOutput,
    Write,
}

pub(super) struct Recipe {
    target: Target,
    offer: Option<Arc<Offer>>,
    busy: Option<Busy>,
    expanded: bool,
    omitted: BTreeSet<usize>,
    page: usize,
    error: Option<String>,
    notice: Option<String>,
}

impl Recipe {
    pub(super) fn new(target: Target) -> Self {
        Self {
            target,
            offer: None,
            busy: None,
            expanded: false,
            omitted: BTreeSet::new(),
            page: 0,
            error: None,
            notice: None,
        }
    }

    pub(super) fn saving(&self) -> bool {
        matches!(self.busy, Some(Busy::PickOutput | Busy::Write))
    }

    fn resolve(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.offer = None;
        self.omitted.clear();
        self.page = 0;
        self.expanded = false;
        self.error = None;
        self.notice = None;
        self.busy = Some(Busy::Resolve);
        let t = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = t
                .files
                .clone()
                .run_async(async move {
                    let result = t
                        .service
                        .environment_recipe(&t.id)
                        .await
                        .map_err(|e| e.message)?;
                    Offer::from_recipe(result)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = None;
                match result {
                    Ok(offer) => s.offer = Some(Arc::new(offer)),
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(token) = self.offer.as_ref().map(|offer| offer.token.clone()) else {
            return;
        };
        let omitted = self.omitted.clone();
        let picker =
            cx.prompt_for_new_path(&self.target.directory, Some("Minecraft-environment.mrpack"));
        self.busy = Some(Busy::PickOutput);
        self.error = None;
        self.notice = None;
        let t = self.target.clone();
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
                    t.files
                        .clone()
                        .run_async(async move {
                            t.service
                                .export_recipe_selection(
                                    &t.id,
                                    &token,
                                    &output_path(path, "mrpack"),
                                    &omitted,
                                )
                                .await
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
                    Ok(true) => {
                        s.notice = Some("下载清单已保存为 .mrpack；没有打包本机文件。".into())
                    }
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

impl Render for Recipe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let mut out = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(small(
                "只分享已核验的公开下载来源。不打包 Mod 本体、配置、存档、账号或本机路径。",
                cx,
            ))
            .child(
                actions().child(
                    Button::new("find-checklist-download-sources")
                        .outline()
                        .label(if matches!(self.busy, Some(Busy::Resolve)) {
                            "正在核对公开来源…"
                        } else if self.offer.is_some() {
                            "重新核对公开来源"
                        } else {
                            "查找可分享的下载来源"
                        })
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.resolve(cx))),
                ),
            );
        if let Some(offer) = &self.offer {
            let n = offer.downloads.len() + offer.manual.len();
            let download = offer
                .sizes
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.omitted.contains(i))
                .fold(0u64, |sum, (_, size)| sum.saturating_add(*size));
            let skipped = self.omitted.range(..offer.downloads.len()).count();
            out = out
                .child(status(
                    "checklist-recipe-summary",
                    format!(
                        "可下载 {} 项 · 需手动取得 {} 项 · 读取问题 {} 项 · 已排除 {} 项 · 下载量 {}",
                        offer.downloads.len()-skipped,
                        offer.manual.len()-(self.omitted.len()-skipped),
                        offer.unreadable,self.omitted.len(),crate::transfers::bytes(download)
                    ),
                    false,
                    cx,
                ))
                .child(
                    actions()
                        .child(
                            Button::new("view-checklist-recipe-details")
                                .ghost()
                                .label(if self.expanded {
                                    "收起条目"
                                } else {
                                    "查看将分享的条目"
                                })
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.expanded = !s.expanded;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("save-checklist-recipe")
                                .primary()
                                .label(if self.saving() {
                                    "正在保存…"
                                } else {
                                    "保存为可导入的清单（.mrpack）…"
                                })
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| s.export(cx))),
                        ),
                );
            if offer.downloads.is_empty() {
                out = out.child(small(
                    "没有核验到公开下载项。导出的配方不会下载这些文件。",
                    cx,
                ));
            }
            if self.expanded {
                out = out.child(small(
                    "仅处理已启用 Mod。缺少已核验公开源的条目仅写手动提示。取消勾选可能缺少依赖。",
                    cx,
                ));
                for (idx, name) in offer
                    .downloads
                    .iter()
                    .chain(&offer.manual)
                    .enumerate()
                    .skip(self.page * 5)
                    .take(5)
                {
                    let kind = if idx < offer.downloads.len() {
                        "引用"
                    } else {
                        "手动"
                    };
                    out = out.child(
                        Checkbox::new(("recipe-entry", idx))
                            .label(format!("{kind} · {name}"))
                            .checked(!self.omitted.contains(&idx))
                            .disabled(busy)
                            .on_click(cx.listener(move |s, on, _, cx| {
                                if *on {
                                    s.omitted.remove(&idx);
                                } else {
                                    s.omitted.insert(idx);
                                }
                                s.notice = None;
                                cx.notify()
                            })),
                    );
                }
                if n > 5 {
                    out = out.child(
                        actions()
                            .child(
                                Button::new("recipe-prev")
                                    .ghost()
                                    .label("上一页")
                                    .disabled(self.page == 0)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.page = s.page.saturating_sub(1);
                                        cx.notify()
                                    })),
                            )
                            .child(small(format!("{} / {}", self.page + 1, n.div_ceil(5)), cx))
                            .child(
                                Button::new("recipe-next")
                                    .ghost()
                                    .label("下一页")
                                    .disabled((self.page + 1) * 5 >= n)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.page += 1;
                                        cx.notify()
                                    })),
                            ),
                    );
                }
            }
        }
        out.children(
            self.error
                .clone()
                .map(|error| status("checklist-recipe-error", error, true, cx)),
        )
        .children(
            self.notice
                .clone()
                .map(|notice| status("checklist-recipe-saved", notice, false, cx)),
        )
    }
}
