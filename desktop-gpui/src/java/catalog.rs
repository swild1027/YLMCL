use super::*;
use chrono::{DateTime, Local};
use ylmcl_contract::{DownloadRecipe, JavaCatalogRequest, JavaInstallRequest};
pub(super) fn release_label(r: &JavaRelease) -> String {
    let published = r
        .published_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| {
            d.with_timezone(&Local)
                .format("%Y年%-m月%-d日 %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "发布日期未知".into());
    format!(
        "{} · {} · {published}",
        r.version,
        if r.release_channel == "beta" {
            "测试版"
        } else {
            "正式版"
        }
    )
}
impl Catalog {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Environment>) -> Self {
        let majors = picker::new(w, cx);
        let packages = picker::new(w, cx);
        let images = picker::new(w, cx);
        let channels = picker::new(w, cx);
        let subs = vec![
            cx.subscribe(&majors, |s, _, Confirm(id): &Confirm, cx| {
                s.catalog.major = id.parse().ok();
                s.fetch_catalog(cx)
            }),
            cx.subscribe(&packages, |s, _, Confirm(id): &Confirm, cx| {
                s.catalog.selected = Some(id.clone());
                cx.notify()
            }),
            cx.subscribe(&images, |s, _, Confirm(id): &Confirm, cx| {
                s.catalog.image = match id.as_str() {
                    "jre" => Some(JavaImageType::Jre),
                    "jdk" => Some(JavaImageType::Jdk),
                    _ => None,
                };
                s.fetch_catalog(cx)
            }),
            cx.subscribe(&channels, |s, _, Confirm(id): &Confirm, cx| {
                s.catalog.beta = id == "beta";
                s.fetch_catalog(cx)
            }),
        ];
        let mut c = Self {
            fold: Default::default(),
            advanced: Default::default(),
            majors,
            packages,
            images,
            channels,
            major: None,
            image: None,
            beta: false,
            releases: Read::Loading,
            selected: None,
            epoch: 0,
            request: None,
            jobs: HashMap::new(),
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../frontend/src/assets/temurin-official.png").to_vec(),
            )),
            _subs: subs,
        };
        c.sync(w, cx);
        c
    }
    fn sync(&mut self, w: &mut Window, cx: &mut App) {
        let mut nums = vec![8, 16, 17, 21, 25];
        if let Some(n) = self.major
            && !nums.contains(&n)
        {
            nums.push(n);
            nums.sort()
        }
        picker::sync(
            &self.majors,
            nums.into_iter()
                .map(|n| Choice::new(n.to_string(), format!("Java {n}"), ""))
                .collect(),
            self.major.map(|n| n.to_string()).as_ref(),
            w,
            cx,
        );
        let image = match self.image {
            Some(JavaImageType::Jre) => "jre",
            Some(JavaImageType::Jdk) => "jdk",
            _ => "auto",
        };
        picker::sync(
            &self.images,
            [
                ("auto", "自动 · 优先 JRE"),
                ("jre", "JRE · 运行游戏"),
                ("jdk", "JDK · 含开发工具"),
            ]
            .map(|(k, l)| Choice::new(k, l, ""))
            .to_vec(),
            Some(&image.to_owned()),
            w,
            cx,
        );
        picker::sync(
            &self.channels,
            vec![
                Choice::new("ga", "正式版", ""),
                Choice::new("beta", "测试版", ""),
            ],
            Some(&(if self.beta { "beta" } else { "ga" }).into()),
            w,
            cx,
        );
        let rows = match &self.releases {
            Read::Ready(rs) => rs
                .iter()
                .map(|r| {
                    Choice::new(
                        &r.id,
                        release_label(r),
                        format!(
                            "{} · {}",
                            if r.image_type == JavaImageType::Jre {
                                "JRE"
                            } else {
                                "JDK"
                            },
                            crate::transfers::bytes(r.size)
                        ),
                    )
                })
                .collect(),
            _ => vec![],
        };
        picker::sync(&self.packages, rows, self.selected.as_ref(), w, cx)
    }
}
impl Environment {
    pub(super) fn catalog_open(
        &mut self,
        recommended: Option<i32>,
        jump: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.catalog.fold.open() || !jump {
            self.catalog.fold.toggle(cx.reduce_motion())
        }
        if let Some(m) = recommended {
            self.catalog.major = Some(m);
            self.catalog.image = None;
            self.catalog.beta = false
        }
        if jump {
            // The catalog is the last section. Resolve the new extent at
            // layout time, even if its heading was off screen before expansion.
            self.page_scroll.scroll_to_bottom();
            self.anchor_focus.focus(w, cx)
        }
        self.fetch_catalog(cx)
    }
    pub(super) fn fetch_catalog(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.catalog;
        c.epoch += 1;
        if let Some(task) = c.request.take() {
            task.abort()
        }
        c.selected = None;
        c.releases = Read::Loading;
        let epoch = c.epoch;
        let (major, open, image, beta) = (c.major, c.fold.open(), c.image, c.beta);
        self.with_window(cx, |s, w, cx| s.catalog.sync(w, cx));
        cx.notify();
        let Some(major) = major.filter(|_| open) else {
            return;
        };
        let svc = self.service.clone();
        let task = self.rt.spawn(async move {
            let fetch = |kind| {
                svc.java_catalog(JavaCatalogRequest {
                    major,
                    image_type: kind,
                    early_access: beta,
                })
            };
            let mut rows = fetch(image.unwrap_or(JavaImageType::Jre)).await?;
            if rows.is_empty() && image.is_none() {
                rows = fetch(JavaImageType::Jdk).await?
            }
            Ok::<_, ylmcl_contract::CommandError>(rows)
        });
        self.catalog.request = Some(task.abort_handle());
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.catalog.epoch != epoch {
                    return;
                }
                s.catalog.request = None;
                // The result may add a download button. Only follow it while
                // still on this page and still at the bottom.
                if s.visible
                    && s.catalog.fold.open()
                    && (s.page_scroll.max_offset().y + s.page_scroll.offset().y).abs() <= px(1.)
                {
                    s.page_scroll.scroll_to_bottom();
                }
                match r {
                    Ok(rows) => {
                        s.catalog.selected = rows.first().map(|r| r.id.clone());
                        s.catalog.releases = Read::Ready(rows)
                    }
                    Err(e) => s.catalog.releases = Read::Failed(e),
                }
                s.with_window(cx, |s, w, cx| s.catalog.sync(w, cx));
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn picked_release(&self) -> Option<&JavaRelease> {
        let Read::Ready(rows) = &self.catalog.releases else {
            return None;
        };
        rows.iter().find(|r| {
            Some(&r.id) == self.catalog.selected.as_ref()
                && Some(r.major) == self.catalog.major
                && self.catalog.image.is_none_or(|i| i == r.image_type)
                && (r.release_channel == "beta") == self.catalog.beta
        })
    }
    pub(super) fn install(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.picked_release().cloned() else {
            return;
        };
        if self.busy
            || self.catalog.jobs.contains_key(&r.id)
            || matches!(&self.inventory,Read::Ready(rs) if rs.iter().any(|j|j.managed_id.as_ref()==Some(&r.id)))
        {
            return;
        }
        self.busy = true;
        self.error = None;
        let svc = self.service.clone();
        let rid = r.id.clone();
        let task = self.rt.spawn_blocking(move || {
            svc.start_download(DownloadRecipe::Java(JavaInstallRequest { release: r }))
        });
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Err(e) => s.error = Some(e),
                    Ok(j) => {
                        s.notice = Some("已提交 Java 安装，可在下载任务中查看进度。".into());
                        s.catalog.jobs.insert(rid.clone(), j.task_id.clone());
                        let svc = s.service.clone();
                        let job = j.task_id;
                        let t = s.rt.spawn(async move {
                            svc.wait_download_attempt(&job, Some(&j.execution_id)).await
                        });
                        cx.spawn(async move |view, cx| {
                            let result = t
                                .await
                                .map_err(|e| e.to_string())
                                .and_then(|r| r.map_err(|e| e.message));
                            let _ = view.update(cx, |s, cx| {
                                s.catalog.jobs.remove(&rid);
                                match result {
                                    Ok(done)
                                        if done.state
                                            == ylmcl_contract::DownloadTaskState::Succeeded =>
                                    {
                                        s.notice = Some("Java 安装完成。".into())
                                    }
                                    Ok(done) => {
                                        s.notice =
                                            Some(done.error.map(|e| e.message).unwrap_or_else(
                                                || format!("Java 任务：{}", done.phase),
                                            ))
                                    }
                                    Err(e) => {
                                        s.notice = Some(format!("暂时无法读取 Java 安装回执：{e}"))
                                    }
                                }
                                if s.visible {
                                    s.inventory_read(InventoryAction::Enter, cx)
                                }
                                cx.notify()
                            });
                        })
                        .detach()
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
