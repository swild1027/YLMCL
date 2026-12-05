use super::*;
use ylmcl_contract::{
    AcquisitionAvailability as Availability, DependencyKind, DownloadRecipe, InstanceSummary,
    ModpackInstallRequest, OnlinePackDownloadRequest, ResourceFilesRequest, ResourceInstallRequest,
    ResourceInstallTarget,
};
fn source(p: &ResourceProject) -> Option<ResourceSource> {
    SOURCES.into_iter().find(|s| s.id() == p.source_id)
}
fn compatible(item: &InstanceSummary, cat: Cat, game: &str, f: &ResourceFile) -> bool {
    item.installed
        && item.game_version() == Some(game)
        && (cat != Cat::Mod
            || item
                .components
                .iter()
                .any(|p| p.id != "game" && f.loaders.contains(&p.id)))
}
fn release(s: &str) -> Option<Vec<u32>> {
    s.split('.').map(|n| n.parse::<u32>().ok()).collect()
}
impl Resources {
    pub(super) fn open_project(
        &mut self,
        p: ResourceProject,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file_epoch += 1;
        self.file_busy = false;
        self.chosen = None;
        self.files = None;
        self.files_error = None;
        let mut games = p.game_versions.clone();
        games.sort_by(|a, b| release(b).cmp(&release(a)).then_with(|| b.cmp(a)));
        games.dedup();
        self.game_id = self
            .scope
            .as_ref()
            .and_then(|r| r.instance.game_version())
            .and_then(|v| games.iter().find(|x| x.as_str() == v))
            .or_else(|| games.first())
            .cloned();
        picker::sync(
            &self.game,
            games.into_iter().map(|g| Choice::new(&g, &g, "")).collect(),
            self.game_id.as_ref(),
            w,
            cx,
        );
        self.project = Some(p);
        if self.game_id.is_some() {
            self.read_files(0, cx)
        }
        cx.notify()
    }
    pub(super) fn read_files(&mut self, offset: u32, cx: &mut Context<Self>) {
        let Some(p) = &self.project else { return };
        let (Some(source), Some(game)) = (source(p), self.game_id.clone()) else {
            return;
        };
        let q = ResourceFilesRequest {
            source,
            project_id: p.project_id.clone(),
            game_version: game,
            loader: None,
            page: PageRequest { offset, limit: 20 },
        };
        self.chosen = None;
        self.files_error = None;
        self.file_busy = true;
        if offset == 0 {
            self.files = None
        }
        self.file_epoch += 1;
        let serial = self.file_epoch;
        let svc = self.service.clone();
        let task = self
            .rt
            .spawn(async move { svc.list_resource_files(q).await });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.file_epoch != serial {
                    return;
                }
                s.file_busy = false;
                match r {
                    Ok(mut next) => {
                        if offset > 0
                            && let Some(mut old) = s.files.take()
                        {
                            old.files.append(&mut next.files);
                            next.files = old.files;
                        }
                        s.files = Some(next)
                    }
                    Err(e) => s.files_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn inspect(&mut self, f: ResourceFile, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.project else { return };
        let Some(game) = self.game_id.as_deref() else {
            return;
        };
        let Some(d) = self.owner.upgrade() else {
            return;
        };
        let rows = d.read(cx).shelf.as_ref();
        let targets: Vec<_> = rows
            .into_iter()
            .flat_map(|s| &s.rows)
            .filter(|r| compatible(&r.instance, self.category, game, &f))
            .map(|r| {
                Choice::new(
                    &r.instance.id,
                    &r.instance.name,
                    crate::player::subtitle(&r.instance),
                )
            })
            .collect();
        let wanted = self
            .scope
            .as_ref()
            .map(|r| &r.instance.id)
            .or_else(|| rows.and_then(|s| s.selected.as_ref()));
        self.target_id = if let Some(id) = wanted {
            targets
                .iter()
                .find(|r| &r.value == id)
                .map(|r| r.value.clone())
        } else if targets.len() == 1 {
            Some(targets[0].value.clone())
        } else {
            None
        };
        picker::sync(&self.destination, targets, self.target_id.as_ref(), w, cx);
        self.name.update(cx, |v, cx| {
            v.set_value(
                format!(
                    "{} {}",
                    p.localized_title.as_ref().unwrap_or(&p.title),
                    f.version_number.as_deref().unwrap_or(game)
                ),
                w,
                cx,
            )
        });
        self.chosen = Some(f);
        self.files_error = None;
        cx.notify()
    }
    fn install(&mut self, cx: &mut Context<Self>) {
        let (Some(f), Some(p), Some(game)) = (&self.chosen, &self.project, self.game_id.as_deref())
        else {
            return;
        };
        let Some(src) = source(p) else { return };
        if self.installing
            || !matches!(
                f.availability,
                Availability::Supported | Availability::CompatibilityUnknown
            )
            || f.project_id != p.project_id
            || f.source_id != src.id()
        {
            return;
        }
        let hash = f
            .checksum
            .as_ref()
            .filter(|c| c.algorithm.eq_ignore_ascii_case("sha1"))
            .map(|c| c.value.clone());
        let svc = self.service.clone();
        let recipe = if self.category == Cat::Modpack {
            let name = self.name.read(cx).value().trim().to_owned();
            if name.is_empty() {
                self.files_error = Some("请输入新实例名称。".into());
                cx.notify();
                return;
            }
            DownloadRecipe::OnlinePack(OnlinePackDownloadRequest {
                pack: ModpackInstallRequest {
                    source: src,
                    project_id: p.project_id.clone(),
                    file_id: f.file_id.clone(),
                    name: Some(name),
                    expected_sha1: hash,
                    java: None,
                },
                installer_java: None,
            })
        } else {
            let Some(d) = self.owner.upgrade() else {
                return;
            };
            let target = d.read(cx).shelf.as_ref().and_then(|s| {
                s.rows.iter().find(|r| {
                    Some(&r.instance.id) == self.target_id.as_ref()
                        && compatible(&r.instance, self.category, game, f)
                })
            });
            let Some(row) = target else {
                self.files_error = Some("原目标已不可用，请重新选择适配的实例。".into());
                cx.notify();
                return;
            };
            let id = row.instance.id.clone();
            let loader = (self.category == Cat::Mod)
                .then(|| {
                    row.instance
                        .components
                        .iter()
                        .find(|c| f.loaders.contains(&c.id))
                        .map(|c| c.id.clone())
                })
                .flatten();
            let target = match self.category {
                Cat::Mod => ResourceInstallTarget::Mods {
                    instance_id: id.clone(),
                },
                Cat::ResourcePack => ResourceInstallTarget::ResourcePacks {
                    instance_id: id.clone(),
                },
                _ => return,
            };
            DownloadRecipe::Resource(ResourceInstallRequest {
                file_label: None,
                source: src,
                project_id: p.project_id.clone(),
                instance_id: id,
                game_version: game.to_owned(),
                loader,
                file_id: f.file_id.clone(),
                expected_sha1: hash,
                target: Some(target),
            })
        };
        self.installing = true;
        let owner = self.owner.clone();
        let source_view = cx.entity_id();
        let task = self.rt.spawn_blocking(move || svc.start_download(recipe));
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            match r {
                Ok(j) => {
                    let _ = v.update(cx, |s, cx| {
                        s.installing = false;
                        s.chosen = None;
                        cx.notify()
                    });
                    let _ = owner.update(cx, |d, cx| {
                        let same = d.page == Page::Resources
                            && d.resources
                                .as_ref()
                                .is_some_and(|r| r.entity_id() == source_view);
                        d.observe_new_job(j.task_id, same, cx)
                    });
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.installing = false;
                        s.files_error = Some(e);
                        cx.notify()
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
    pub(super) fn detail_view(&self, cx: &Context<Self>) -> Div {
        let p = self.project.as_ref().unwrap();
        let t = cx.theme();
        let label = p.localized_title.as_ref().unwrap_or(&p.title).clone();
        let mut page = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div().child(
                    Button::new("resource-back")
                        .ghost()
                        .label(if self.chosen.is_some() {
                            "返回文件列表"
                        } else {
                            "返回资源目录"
                        })
                        .disabled(self.installing)
                        .on_click(cx.listener(|s, _, _, cx| {
                            if s.chosen.take().is_none() {
                                s.project = None;
                                s.file_epoch += 1;
                            }
                            s.files_error = None;
                            cx.notify()
                        })),
                ),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(label),
            )
            .children(
                p.summary
                    .clone()
                    .map(|s| div().text_color(t.muted_foreground).child(s)),
            );
        if let Some(f) = &self.chosen {
            page = page
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(
                    if self.category == Cat::Modpack {
                        "下载整合包"
                    } else {
                        "确认下载"
                    },
                ))
                .child(f.file_name.clone())
                .child(
                    div()
                        .text_sm()
                        .text_color(t.muted_foreground)
                        .child(format!(
                            "{} · {}{}",
                            if p.source_id == SOURCES[0].id() {
                                SOURCE_LABELS[0]
                            } else {
                                SOURCE_LABELS[1]
                            },
                            self.game_id.as_deref().unwrap_or("—"),
                            f.size_bytes.map_or_else(String::new, |v| format!(
                                " · {}",
                                crate::transfers::bytes(v)
                            ))
                        )),
                );
            if self.category == Cat::Modpack {
                page = page.child("新实例名称").child(
                    Input::new(&self.name)
                        .aria_label("新实例名称")
                        .disabled(self.installing),
                )
            } else {
                page = page.child("目标实例").child(
                    Field::new(&self.destination)
                        .accessibility_label("目标实例")
                        .placeholder("选择已安装且适配的实例")
                        .disabled(self.installing),
                );
            }
            for dep in &f.dependencies {
                if dep.kind != DependencyKind::Embedded {
                    page = page.child(format!(
                        "{} · {}",
                        match dep.kind {
                            DependencyKind::Required => "必需依赖",
                            DependencyKind::Optional => "可选依赖",
                            DependencyKind::Incompatible => "不兼容",
                            _ => unreachable!(),
                        },
                        dep.project_id
                    ));
                }
            }
            page = page.child(
                div().child(
                    Button::new("confirm-resource")
                        .primary()
                        .label(if self.category == Cat::Modpack {
                            "下载并安装整合包"
                        } else {
                            "确认安装"
                        })
                        .disabled(
                            self.installing
                                || (!matches!(
                                    f.availability,
                                    Availability::Supported | Availability::CompatibilityUnknown
                                ))
                                || (self.category != Cat::Modpack && self.target_id.is_none()),
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.install(cx))),
                ),
            );
        } else {
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child("Minecraft 版本")
                    .child(
                        div().w(px(215.)).child(
                            Field::new(&self.game)
                                .accessibility_label("资源游戏版本")
                                .placeholder("来源未提供游戏版本")
                                .disabled(self.game_id.is_none()),
                        ),
                    ),
            );
            if self.file_busy {
                page = page.child("正在读取发布文件…")
            }
            if let Some(files) = &self.files {
                if files.files.is_empty() {
                    page = page.child(
                        files
                            .empty_reason
                            .clone()
                            .unwrap_or_else(|| "没有适配的发布文件。".into()),
                    )
                }
                for f in &files.files {
                    let item = f.clone();
                    page = page.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .border_t_1()
                            .border_color(t.border)
                            .py_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                        f.version_name.as_ref().unwrap_or(&f.file_name).clone(),
                                    ))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(t.muted_foreground)
                                            .child(f.file_name.clone()),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!("file-{}", f.file_id)))
                                    .outline()
                                    .label(if f.availability == Availability::SourceRestricted {
                                        "来源受限"
                                    } else {
                                        "查看文件"
                                    })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.inspect(item.clone(), w, cx)
                                    })),
                            ),
                    );
                }
                if files.page.has_more {
                    let offset = files.page.offset.saturating_add(files.page.limit);
                    page = page.child(
                        Button::new("more-files")
                            .ghost()
                            .disabled(self.file_busy)
                            .label("更多文件")
                            .on_click(cx.listener(move |s, _, _, cx| s.read_files(offset, cx))),
                    )
                }
            }
        }
        if let Some(e) = &self.files_error {
            page = page.child(div().text_color(t.danger).child(e.clone()));
            if self.chosen.is_none() {
                page = page.child(
                    Button::new("files-retry")
                        .ghost()
                        .label("重试")
                        .on_click(cx.listener(|s, _, _, cx| s.read_files(0, cx))),
                )
            }
        }
        page
    }
}
