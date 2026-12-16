use super::*;
use ylmcl_app::catalog_provider::{AcquisitionCapability, CatalogRelease, canonical_work};
use ylmcl_contract::{CatalogPackDownloadRequest, CatalogPackRelease, DownloadRecipe};

pub(super) struct Detail {
    provider: CatalogProvider,
    releases: Option<Result<Vec<CatalogRelease>, String>>,
}

impl Resources {
    pub(super) fn open_provider_project(
        &mut self,
        provider: CatalogProvider,
        project: ResourceProject,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if provider.project_link(&project).is_none() {
            return;
        }
        self.park_result_delivery(cx);
        self.stop_fetching_files();
        self.return_row = Some((
            format!("{}:{}", project.source_id, project.project_id),
            cx.focus_handle(),
        ));
        self.detail_scroll.set_offset(point(px(0.), px(0.)));
        self.project = Some(project);
        self.provider_detail = Some(Detail {
            provider,
            releases: None,
        });
        self.back.focus(w, cx);
        self.read_provider_releases(cx);
        cx.notify();
    }

    pub(super) fn editions_view(
        &self,
        current: &ResourceProject,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let editions = self.feed.editions(current);
        if editions.len() < 2 {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child("同一项目的其他发行源：")
                .children(
                    editions
                        .iter()
                        .filter(|r| {
                            r.source_id != current.source_id || r.project_id != current.project_id
                        })
                        .filter_map(|row| {
                            let provider = CatalogProvider::find(&row.source_id)?;
                            let row = row.clone();
                            Some(
                                Button::new(SharedString::from(format!(
                                    "catalog-edition:{}",
                                    provider.id()
                                )))
                                .outline()
                                .label(provider.label())
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        let anchor = s.return_row.clone();
                                        if provider.legacy().is_some() {
                                            s.open_project(row.as_ref().clone(), w, cx);
                                        } else {
                                            s.open_provider_project(
                                                provider,
                                                row.as_ref().clone(),
                                                w,
                                                cx,
                                            );
                                        }
                                        s.return_row = anchor;
                                    },
                                )),
                            )
                        }),
                ),
        )
    }

    fn read_provider_releases(&mut self, cx: &mut Context<Self>) {
        let (Some(project), Some(detail)) = (&self.project, &mut self.provider_detail) else {
            return;
        };
        let provider = detail.provider;
        if !matches!(provider.acquisition(), AcquisitionCapability::NativePack) {
            return;
        }
        detail.releases = None;
        let project = project.clone();
        self.stop_fetching_files();
        let generation = self.file_epoch;
        let service = self.service.clone();
        let task = self.rt.spawn(async move {
            service
                .catalog_releases(provider, &project)
                .await
                .map_err(|e| e.message)
        });
        self.file_request = Some(task.abort_handle());
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.file_epoch != generation {
                    return;
                }
                s.file_request = None;
                if let Some(detail) = &mut s.provider_detail {
                    detail.releases = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn install_catalog_release(
        &mut self,
        release: CatalogPackRelease,
        name: String,
        cx: &mut Context<Self>,
    ) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.note = None;
        let service = self.service.clone();
        let worker = self.rt.clone();
        let owner = self.owner.clone();
        let from = self.view_id;
        let task = worker.spawn_blocking({
            let service = service.clone();
            move || {
                service
                    .start_download(DownloadRecipe::CatalogPack(CatalogPackDownloadRequest {
                        release,
                        name: Some(name),
                    }))
                    .map_err(|error| error.message)
            }
        });
        cx.spawn(async move |view, cx| {
            let accepted = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let status = match accepted {
                Ok(status) => status,
                Err(error) => {
                    let _ = view.update(cx, |s, cx| {
                        s.installing = false;
                        s.note = Some(error);
                        cx.notify();
                    });
                    return;
                }
            };
            let id = status.task_id;
            let _ = view.update(cx, |s, cx| {
                s.installing = false;
                cx.notify();
            });
            let _ = owner.update(cx, |d, cx| {
                let same = d.page == Page::Resources
                    && d.resources.as_ref().is_some_and(|r| r.entity_id() == from);
                d.observe_new_job(id, same, cx)
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn provider_detail_view(&self, cx: &mut Context<Self>) -> Div {
        let Some(detail) = &self.provider_detail else {
            return div();
        };
        let Some(row) = &self.project else {
            return div();
        };
        let provider = detail.provider;
        let theme = cx.theme();
        let title = row.localized_title.as_ref().unwrap_or(&row.title).clone();
        let link = provider.project_link(row);
        let wiki = artwork::site(row.mcmod_url.as_deref(), &["www.mcmod.cn"]);
        let hint = if provider.acquisition() == AcquisitionCapability::NativePack {
            "选择版本后会下载并建立新实例；安装完成后会提示，不会自动启动游戏。"
        } else {
            "该来源没有面向客户端实例的一键安装能力。"
        };
        let pack_name = title.clone();
        let mut panel = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .pb_4()
            .child(
                div().flex().child(
                    Button::new("provider-project-back")
                        .ghost()
                        .icon(Icon::from(IconName::ArrowLeft))
                        .track_focus(&self.back)
                        .label("返回资源目录")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.stop_fetching_files();
                            s.provider_detail = None;
                            s.project = None;
                            crate::catalog_feed::restore_focus(
                                s.return_row.as_ref().map(|r| r.1.clone()),
                                w,
                                cx,
                            );
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(provider.provenance()),
            )
            .children(row.summary.clone().map(|text| div().child(text)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(link.map(|url| {
                        Button::new("provider-project-page")
                            .outline()
                            .label("打开来源页面")
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    }))
                    .children(wiki.map(|url| {
                        Button::new("provider-project-wiki")
                            .outline()
                            .label("在 MC 百科查看")
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    }))
                    .when(
                        canonical_work(row).is_some() && provider != CatalogProvider::Gtnh,
                        |d| {
                            d.child(
                                Button::new("provider-related-gtnh")
                                    .outline()
                                    .label("查看 GTNH 官方发布")
                                    .on_click(|_, _, cx| {
                                        cx.open_url(CatalogProvider::Gtnh.website())
                                    }),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(hint),
            );

        panel = panel.children(self.note.clone().map(|error| {
            div()
                .id("provider-install-error")
                .role(Role::Alert)
                .child(error)
        }));
        panel = panel.children(self.editions_view(row, cx));
        if matches!(provider.acquisition(), AcquisitionCapability::NativePack) {
            panel = match &detail.releases {
                None => panel.child(
                    div()
                        .id("provider-loading")
                        .role(Role::Status)
                        .aria_label("正在读取来源版本…")
                        .child("正在读取来源版本…"),
                ),
                Some(Err(message)) => panel
                    .child(
                        div()
                            .id("provider-failure")
                            .role(Role::Alert)
                            .aria_label(message.clone())
                            .child(message.clone()),
                    )
                    .child(
                        div().child(
                            Button::new("provider-retry")
                                .outline()
                                .label("重试")
                                .on_click(cx.listener(|s, _, _, cx| s.read_provider_releases(cx))),
                        ),
                    ),
                Some(Ok(releases)) if releases.is_empty() => {
                    panel.child("没有发现可在启动器内保存的托管文件，请打开来源页面。")
                }
                Some(Ok(releases)) => {
                    panel.children(releases.iter().filter_map(|release| {
                        let release_key = release.install.clone()?;
                        let label = release.label.clone();
                        let name = format!("{} · {}", pack_name, release.label);
                        Some(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .py_2()
                                .border_t_1()
                                .border_color(cx.theme().border)
                                .child(div().min_w_0().truncate().child(label))
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "provider-install:{}#{}",
                                        release.address, release.label
                                    )))
                                    .primary()
                                    .label("下载安装")
                                    .disabled(self.installing)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.install_catalog_release(
                                            release_key.clone(),
                                            name.clone(),
                                            cx,
                                        )
                                    })),
                                ),
                        )
                    }))
                }
            };
        }
        panel
    }
}
