use super::*;
use ylmcl_contract::{
    AcquisitionAvailability as Availability, DownloadRecipe, InstanceSummary,
    ModpackInstallRequest, OnlinePackDownloadRequest, ResourceFilesRequest, ResourceInstallRequest,
    ResourceInstallTarget,
};
pub(super) struct Delivery {
    pub(super) job: String,
    pub(super) retired: bool,
    execution: String,
    file: String,
    pub(super) project: String,
    pub(super) source: String,
    pub(super) instance: String,
    pub(super) status: String,
    pub(super) receipt: Option<ylmcl_contract::ResourceReceipt>,
}
fn source(p: &ResourceProject) -> Option<ResourceSource> {
    CatalogProvider::find(&p.source_id).and_then(CatalogProvider::legacy)
}
pub(super) fn compatible(item: &InstanceSummary, cat: Cat, game: &str, f: &ResourceFile) -> bool {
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
pub(super) fn game_range(values: &[String]) -> String {
    let mut releases: Vec<_> = values
        .iter()
        .filter_map(|v| release(v).map(|r| (r, v)))
        .collect();
    releases.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    match (releases.first(), releases.last()) {
        (Some((_, a)), Some((_, b))) if a != b => format!("{a} – {b}"),
        (Some((_, a)), _) => a.to_string(),
        _ => values.first().cloned().unwrap_or_else(|| "—".into()),
    }
}
impl Resources {
    pub(super) fn open_project(
        &mut self,
        p: ResourceProject,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider_detail = None;
        self.stop_fetching_files();
        self.park_result_delivery(cx);
        self.mount_project_fields(w, cx);
        self.return_row = Some((
            format!("{}:{}", p.source_id, p.project_id),
            cx.focus_handle(),
        ));
        self.detail_scroll.set_offset(point(px(0.), px(0.)));
        self.loader_id = self
            .filters
            .selected
            .loader(self.category)
            .unwrap_or_default()
            .to_owned();
        self.back.focus(w, cx);
        self.file_epoch += 1;
        self.file_busy = false;
        self.chosen = None;
        self.files = None;
        self.files_error = None;
        let mut games = p.game_versions.clone();
        games.sort_by(|a, b| release(b).cmp(&release(a)).then_with(|| b.cmp(a)));
        games.dedup();
        let filter = self.filters.selected.game();
        self.game_id = filter.map(str::to_owned).or_else(|| {
            self.scope
                .as_ref()
                .and_then(|r| r.instance.game_version())
                .or_else(|| self.filters.current_game())
                .and_then(|v| games.iter().find(|g| g.as_str() == v))
                .or_else(|| games.first())
                .cloned()
        });
        // Scope set on the browse page is authoritative for this lookup. A provider
        // can omit the version from the project summary; still try its exact files.
        if let Some(id) = filter.filter(|v| !games.iter().any(|g| g == *v)) {
            games.insert(0, id.to_owned());
        }
        picker::sync(
            &self.project_fields().game,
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
    pub(super) fn stop_fetching_files(&mut self) {
        self.file_epoch += 1;
        if let Some(task) = self.file_request.take() {
            task.abort();
        }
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
            loader: if self.category == Cat::DataPack && source == ResourceSource::Modrinth {
                Some("datapack".into())
            } else {
                (!self.loader_id.is_empty()).then(|| self.loader_id.clone())
            },
            page: PageRequest { offset, limit: 20 },
        };
        self.chosen = None;
        self.files_error = None;
        self.file_busy = true;
        if offset == 0 {
            self.files = None
        }
        self.stop_fetching_files();
        let serial = self.file_epoch;
        let svc = self.service.clone();
        let task = self
            .rt
            .spawn(async move { svc.list_resource_files(q).await });
        self.file_request = Some(task.abort_handle());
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
                s.file_request = None;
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
    pub(super) fn inspect(&mut self, f: ResourceFile, w: &mut Window, cx: &mut Context<Self>) {
        if self.project.is_none() || self.game_id.is_none() {
            return;
        }
        self.mount_install_fields(w, cx);
        let Some(p) = &self.project else { return };
        let Some(game) = self.game_id.as_deref() else {
            return;
        };
        let fields = self.install_fields();
        fields.name.update(cx, |v, cx| {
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
        fields.game_java.update(cx, |i, cx| i.set_value("", w, cx));
        fields
            .installer_java
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.chosen = Some(f);
        self.sync_targets(true, w, cx);
        self.read_worlds(cx);
        self.overlay(false, w, cx);
        self.files_error = None;
        cx.notify()
    }
    pub(super) fn install(&mut self, cx: &mut Context<Self>) {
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
        let mut reviewed_world = None;
        let recipe = if self.category == Cat::Modpack {
            let name = self
                .install_fields()
                .name
                .read(cx)
                .value()
                .trim()
                .to_owned();
            if name.is_empty() {
                self.files_error = Some("请输入新实例名称。".into());
                cx.notify();
                return;
            }
            DownloadRecipe::OnlinePack(OnlinePackDownloadRequest {
                pack: ModpackInstallRequest {
                    update_from: None,
                    source: src,
                    project_id: p.project_id.clone(),
                    file_id: f.file_id.clone(),
                    name: Some(name),
                    expected_sha1: hash,
                    java: nonempty_path(&self.install_fields().game_java, cx),
                },
                installer_java: if f
                    .loaders
                    .iter()
                    .any(|v| matches!(v.as_str(), "forge" | "neoforge"))
                {
                    nonempty_path(&self.install_fields().installer_java, cx)
                } else {
                    None
                },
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
                Cat::ShaderPack => ResourceInstallTarget::ShaderPacks {
                    instance_id: id.clone(),
                },
                Cat::DataPack => {
                    let Some(world) = self.worlds.as_ref().ok().and_then(|list| {
                        list.iter()
                            .find(|w| Some(w.folder()) == self.world_id.as_deref())
                    }) else {
                        return;
                    };
                    reviewed_world = Some(world.clone());
                    ResourceInstallTarget::DataPacks {
                        instance_id: id.clone(),
                        world_id: world.folder().to_owned(),
                    }
                }
                _ => return,
            };
            DownloadRecipe::Resource(ResourceInstallRequest {
                file_label: cx
                    .global::<crate::preferences::Preferences>()
                    .naming
                    .label(p.localized_title.as_ref().unwrap_or(&p.title)),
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
        let single = match &recipe {
            DownloadRecipe::Resource(r) => Some((
                r.instance_id.clone(),
                r.project_id.clone(),
                r.source.id().to_owned(),
                r.file_id.clone(),
            )),
            _ => None,
        };
        let jump = single.is_none();
        self.installing = true;
        let window = self.window;
        let owner = self.owner.clone();
        let source_view = cx.entity_id();
        let epoch = self.world_epoch;
        let task = self.rt.spawn_blocking(move || {
            match (recipe, reviewed_world) {
                (DownloadRecipe::Resource(req), Some(world)) => {
                    let instance = req.instance_id.clone();
                    svc.start_data_pack_download(req, world.clone())
                        .map_err(|error| {
                            // Re-read on failure only. An unrelated failure does
                            // not invalidate a still-current player selection.
                            let rows = svc.review_resource_worlds(&instance).map_err(|e| e.message);
                            let changed = !rows.as_ref().is_ok_and(|all| all.contains(&world));
                            (error.message, changed.then_some(rows))
                        })
                }
                (recipe, None) => svc.start_download(recipe).map_err(|e| (e.message, None)),
                _ => Err(("数据包的目标世界已变化，请重新选择。".into(), None)),
            }
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.unwrap_or_else(|e| Err((e.to_string(), None)));
            match r {
                Ok(j) => {
                    let _ = v.update(cx, |s, cx| {
                        s.installing = false;
                        s.chosen = None;
                        if let Some((target, project, source, file)) = single {
                            s.watch_receipt(
                                Delivery {
                                    job: j.task_id.clone(),
                                    execution: j.execution_id.clone(),
                                    instance: target,
                                    project,
                                    source,
                                    file,
                                    status: "已提交下载，可以继续浏览。".into(),
                                    receipt: None,
                                    retired: false,
                                },
                                cx,
                            )
                        }
                        cx.notify()
                    });
                    let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
                    let _ = owner.update(cx, |d, cx| {
                        let same = d.page == Page::Resources
                            && d.resources
                                .as_ref()
                                .is_some_and(|r| r.entity_id() == source_view);
                        if jump {
                            d.observe_new_job(j.task_id, same, cx)
                        }
                    });
                }
                Err((message, worlds)) => {
                    let _ = v.update(cx, |s, cx| {
                        s.installing = false;
                        if let Some(rows) = worlds
                            && s.world_epoch == epoch
                        {
                            s.world_epoch += 1;
                            s.world_loading = false;
                            s.world_id = None;
                            s.worlds = rows;
                        }
                        s.files_error = Some(message);
                        cx.notify()
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
    pub(crate) fn shows_delivery(&self, job: &str) -> bool {
        self.delivery
            .as_ref()
            .zip(self.project.as_ref())
            .is_some_and(|(d, p)| {
                !d.retired && d.job == job && d.source == p.source_id && d.project == p.project_id
            })
    }

    pub(crate) fn tracks_delivery(&self, id: &str) -> bool {
        self.delivery
            .as_ref()
            .is_some_and(|d| d.job == id && !d.retired)
    }

    pub(crate) fn sync_delivery(
        &mut self,
        id: &str,
        attempt: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if !self.tracks_delivery(id) {
            return;
        }
        let Some(mut d) = self.delivery.take() else {
            return;
        };
        if let Some(execution) = attempt {
            if d.execution == execution {
                self.delivery = Some(d);
                return;
            }
            d.execution = execution.to_owned();
            d.status = "正在重试下载。".into();
            d.receipt = None;
            self.watch_receipt(d, cx);
        } else if d.receipt.is_some() {
            // An installed file can still be checked after its history row is gone.
            d.retired = true;
            self.delivery = Some(d);
        }
        cx.notify();
    }

    fn watch_receipt(&mut self, d: Delivery, cx: &mut Context<Self>) {
        let job = d.job.clone();
        let execution = d.execution.clone();
        let instance = d.instance.clone();
        let project = d.project.clone();
        let source = d.source.clone();
        let file = d.file.clone();
        self.delivery = Some(d);
        let svc = self.service.clone();
        let id = job.clone();
        let attempt = execution.clone();
        let task = self.rt.spawn(async move {
            let snap = svc.wait_download(&id).await.map_err(|e| e.message)?;
            if snap.execution_id != attempt {
                return Err("任务已更新，请核对当前进度。".to_owned());
            }
            if snap.state == ylmcl_contract::DownloadTaskState::Cancelled
                && snap.persistence_error.is_none()
            {
                return Ok(None);
            }
            if snap.state != ylmcl_contract::DownloadTaskState::Succeeded {
                return Err(snap
                    .error
                    .map(|e| crate::transfers::resource_summary(&e))
                    .unwrap_or_else(|| "任务尚未成功完成，请在下载任务查看。".into()));
            }
            let r: ylmcl_contract::ResourceInstallResponse =
                serde_json::from_value(snap.result.ok_or("未取得安装回执")?)
                    .map_err(|e| e.to_string())?;
            if r.instance_id != instance
                || r.receipt.instance_id != instance
                || r.receipt.project_id != project
                || r.receipt.source_id != source
                || r.receipt.file_id != file
            {
                return Err("安装回执与所选文件或实例不一致，请核对任务。".into());
            }
            Ok(Some(r))
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if let Some(d) = s
                    .delivery
                    .as_mut()
                    .filter(|d| d.job == job && d.execution == execution && !d.retired)
                {
                    match r {
                        Ok(None) => s.delivery = None,
                        Ok(Some(r)) => {
                            d.status = format!(
                                "{} · {}",
                                if r.reused {
                                    "已复用已安装文件"
                                } else {
                                    "安装完成"
                                },
                                r.receipt.relative_path
                            );
                            d.receipt = Some(r.receipt)
                        }
                        Err(e) => d.status = e,
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }
    pub(super) fn read_worlds(&mut self, cx: &mut Context<Self>) {
        self.world_epoch += 1;
        self.world_id = None;
        self.worlds = Ok(vec![]);
        self.world_loading = false;
        if self.category != Cat::DataPack || self.chosen.is_none() {
            return;
        }
        let Some(id) = self.target_id.clone() else {
            return;
        };
        let key = self.world_epoch;
        self.world_loading = true;
        let svc = self.service.clone();
        let job = self
            .rt
            .spawn_blocking(move || svc.review_resource_worlds(&id));
        cx.spawn(async move |v, cx| {
            let r = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.world_epoch == key {
                    s.world_loading = false;
                    s.worlds = r;
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
}
fn nonempty_path(f: &Entity<InputState>, cx: &App) -> Option<std::path::PathBuf> {
    let v = f.read(cx).value();
    (!v.trim().is_empty()).then(|| v.trim().into())
}
