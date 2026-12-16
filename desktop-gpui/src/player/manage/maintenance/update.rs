use super::*;
use crate::picker::{self, Choice, Confirm, Picker};
use gpui_kit::component::{
    Disableable,
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use ylmcl_contract::{
    AcquisitionAvailability, DownloadRecipe, FileAction, ImportModpackRequest,
    LocalPackDownloadRequest, ModpackInstallRequest, OnlinePackDownloadRequest, PackUpdatePreview,
    PackAddonSelection, PackUpdateBinding, PageRequest, PlatformPackOrigin, ResourceFile,
    ResourceFilesRequest, ResourceSource,
};

struct LocalReview {
    path: PathBuf,
    data: PackUpdatePreview,
    conflicts: usize,
    evidence: Vec<Entity<Evidence>>,
    space: String,
}

enum Candidate {
    Local(Box<LocalReview>),
    Platform(String),
}

pub(super) struct Update {
    target: Target,
    origin: Option<PlatformPackOrigin>,
    reading_origin: bool,
    origin_error: Option<String>,
    releases: Vec<ResourceFile>,
    next_page: Option<u32>,
    loaded: bool,
    empty_page: Option<String>,
    releases_picker: Picker,
    _subscriptions: [Subscription; 2],
    name: Entity<InputState>,
    candidate: Option<Candidate>,
    platform_review: Option<Box<LocalReview>>,
    keep: bool,
    carry: bool,
    selected_addons: std::collections::BTreeSet<u64>,
    cover_addons: bool,
    checking: Option<&'static str>,
    submitting: bool,
    error: Option<String>,
}

impl Update {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let releases_picker = picker::new(w, cx);
        let selected = cx.subscribe(&releases_picker, |s: &mut Self, _, Confirm(id), cx| {
            if !s.busy() && s.releases.iter().any(|f| f.file_id == *id) {
                s.candidate = Some(Candidate::Platform(id.clone()));
                s.platform_review = None;
                s.carry = false;
                s.reset_addons();
                s.error = None;
                cx.notify();
            }
        });
        let name = cx.new(|cx| {
            InputState::new(w, cx).default_value(format!("{}（新包）", target.instance.name))
        });
        let text = cx.subscribe(&name, |_: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let mut s = Self {
            target,
            origin: None,
            reading_origin: false,
            origin_error: None,
            releases: Vec::new(),
            next_page: Some(0),
            loaded: false,
            empty_page: None,
            releases_picker,
            _subscriptions: [selected, text],
            name,
            candidate: None,
            platform_review: None,
            keep: false,
            carry: false,
            selected_addons: Default::default(),
            cover_addons: false,
            checking: None,
            submitting: false,
            error: None,
        };
        s.read_origin(cx);
        s
    }

    pub(super) fn submitting(&self) -> bool {
        self.submitting
    }
    fn busy(&self) -> bool {
        self.reading_origin || self.checking.is_some() || self.submitting
    }

    fn reset_addons(&mut self) {
        self.selected_addons.clear();
        self.cover_addons = false;
    }

    fn binding(&self, review: &LocalReview) -> PackUpdateBinding {
        let mut binding = review.data.binding.clone();
        binding.merge_token = self.carry.then(|| review.data.merge_token.clone()).flatten();
        let offers: Vec<_> = review.data.addon_offers.iter()
            .filter(|o| self.selected_addons.contains(&o.id)).cloned().collect();
        binding.addons = (!offers.is_empty()).then_some(PackAddonSelection {
            offers,
            cover: self.cover_addons,
        });
        binding
    }

    fn read_origin(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let target = self.target.clone();
        self.reading_origin = true;
        self.origin_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run(move || target.app.platform_pack_origin(&target.instance.id))
                .await
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.reading_origin = false;
                match result {
                    Ok(o) => s.origin = o,
                    Err(e) => s.origin_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let (Some(origin), Some(game), Some(offset)) = (
            &self.origin,
            self.target.instance.game_version(),
            self.next_page,
        ) else {
            return;
        };
        if self.busy() {
            return;
        }
        let request = ResourceFilesRequest {
            source: origin.source,
            project_id: origin.project_id.clone(),
            game_version: game.to_owned(),
            loader: self
                .target
                .instance
                .components
                .iter()
                .find(|c| c.id != "game")
                .map(|c| c.id.clone()),
            page: PageRequest { offset, limit: 30 },
        };
        let target = self.target.clone();
        let window = target.window;
        self.checking = Some("正在读取适配的发行文件…");
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let expected = request.clone();
            let result = target
                .files
                .run_async(async move { target.app.list_resource_files(request).await })
                .await
                .and_then(|r| r.map_err(|e| e.message))
                .and_then(|r| {
                    if r.source_id != expected.source.id()
                        || r.project_id != expected.project_id
                        || r.game_version != expected.game_version
                        || r.loader != expected.loader
                        || r.page.offset != expected.page.offset
                        || r.page.limit == 0
                        || r.files
                            .iter()
                            .any(|f| f.source_id != r.source_id || f.project_id != r.project_id)
                    {
                        return Err("发行文件的来源或适配范围与当前实例不符，请重新读取。".into());
                    }
                    r.validate().map_err(|e| e.message)?;
                    Ok(r)
                });
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.checking = None;
                    match result {
                        Ok(r) => {
                            let origin = s.origin.as_ref().expect("origin owns the request");
                            let mut seen: std::collections::HashSet<_> =
                                s.releases.iter().map(|f| f.file_id.clone()).collect();
                            let already_installed = &origin.file_id;
                            s.releases.extend(r.files.into_iter().filter(|f| {
                                &f.file_id != already_installed && seen.insert(f.file_id.clone())
                            }));
                            s.loaded = true;
                            s.next_page = r
                                .page
                                .has_more
                                .then(|| r.page.offset.checked_add(r.page.limit))
                                .flatten();
                            s.empty_page = s.releases.is_empty().then(|| {
                                r.empty_reason
                                    .unwrap_or_else(|| "这一页没有其他适配的发行文件。".into())
                            });
                            s.sync_picker(w, cx);
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn sync_picker(&self, w: &mut Window, cx: &mut Context<Self>) {
        let options = self
            .releases
            .iter()
            .map(|f| {
                Choice::new(
                    f.file_id.clone(),
                    f.version_name
                        .clone()
                        .unwrap_or_else(|| f.file_name.clone()),
                    if f.availability == AcquisitionAvailability::Supported {
                        f.file_name.clone()
                    } else {
                        format!("当前不可安装 · {}", f.file_name)
                    },
                )
            })
            .collect();
        let selected = match &self.candidate {
            Some(Candidate::Platform(id)) => Some(id),
            _ => None,
        };
        picker::sync(&self.releases_picker, options, selected, w, cx);
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        self.pick_input(None,cx)
    }
    fn pick_input(&mut self,source:Option<PathBuf>,cx:&mut Context<Self>){
        if self.busy() {
            return;
        }
        self.checking = Some("正在选择本地候选包…");
        self.error = None;
        cx.notify();
        let chosen = archive_picker("选择新版本的本地整合包",source,cx);
        let target = self.target.clone();
        let window = target.window;
        cx.spawn(async move |view, cx| {
            let result = async {
                let Some(path) = chosen.await? else {
                    return Ok(None);
                };
                let _ = window.update(cx, |_, w, cx| {
                    view.update(cx, |s, cx| {
                        s.candidate = None;
                        s.platform_review = None;
                        s.checking = Some("正在核对候选包与本机改动…");
                        s.sync_picker(w, cx);
                        cx.notify();
                    })
                });
                let size_path = path.clone();
                let check = target.app;
                let preview_path = path.clone();
                let id = target.instance.id;
                let result = target
                    .files
                    .run_async(async move { check.pack_update_preview(&id, preview_path).await })
                    .await
                    .and_then(|v| v.map_err(|e| e.message))?;
                let space = reserve_label(
                    target
                        .files
                        .run(move || AppService::pack_reserve_estimate(&size_path))
                        .await
                        .and_then(|r| r.map_err(|e| e.message)),
                );
                Ok::<_, String>(Some((path, result, space)))
            }
            .await;
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.checking = None;
                    match result {
                        Ok(Some((path, data, space))) => {
                            s.keep = false;
                            s.carry = false;
                            s.reset_addons();
                            s.candidate = Some(Candidate::Local(reviewed(path, data, space, cx)));
                            s.sync_picker(w, cx);
                        }
                        Ok(None) => {}
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn review_platform(&mut self, cx: &mut Context<Self>) {
        let (Some(origin), Some(file)) = (&self.origin, self.selected_file()) else { return };
        let target = self.target.clone();
        let name = file.file_name.clone();
        let mut request = ModpackInstallRequest {
            source: origin.source, project_id: origin.project_id.clone(), file_id: file.file_id.clone(),
            expected_sha1: None, name: None, java: None, update_from: None,
        };
        request.expected_sha1 = file.checksum.as_ref().filter(|hash| hash.algorithm.eq_ignore_ascii_case("sha1")).map(|hash| hash.value.clone());
        self.platform_review = None;
        self.checking = Some("正在核对发行文件与本机改动…");
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target.files.run_async(async move {
                target.app.preview_online_pack_update(&target.instance.id, request).await
            }).await.and_then(|result| result.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                s.checking = None;
                match result {
                    Ok(data) => {
                        s.carry = false;
                        s.reset_addons();
                        s.platform_review = Some(reviewed(PathBuf::from(name), data, "平台试装不保留整包副本。".into(), cx));
                    }
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        }).detach();
    }

    fn selected_file(&self) -> Option<&ResourceFile> {
        match &self.candidate {
            Some(Candidate::Platform(id)) => self.releases.iter().find(|f| &f.file_id == id),
            _ => None,
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        !self.busy()
            && !self.name.read(cx).value().trim().is_empty()
            && match &self.candidate {
                Some(Candidate::Local(review)) => !review.data.same_archive,
                Some(Candidate::Platform(_)) => {
                    self.origin.is_some() && self.platform_review.as_ref().is_some_and(|review| !review.data.same_archive)
                        && self.selected_file().is_some_and(|file| {
                            file.availability == AcquisitionAvailability::Supported
                        })
                }
                None => false,
            }
    }

    pub(super) fn recipe(&self, cx: &App) -> Option<DownloadRecipe> {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return None;
        }
        match &self.candidate {
            Some(Candidate::Local(review)) if !review.data.same_archive => {
                let binding = self.binding(review);
                Some(DownloadRecipe::ImportPack(LocalPackDownloadRequest {
                    pack: ImportModpackRequest {
                        path: review.path.clone(),
                        name: Some(name),
                        java: None,
                        keep_repair_materials: Some(self.keep),
                        update_from: Some(binding),
                    },
                    installer_java: None,
                }))
            }
            Some(Candidate::Platform(_)) => {
                let origin = self.origin.as_ref()?;
                let file = self.selected_file()?;
                if file.availability != AcquisitionAvailability::Supported {
                    return None;
                }
                let sha1 = file
                    .checksum
                    .as_ref()
                    .filter(|v| v.algorithm.eq_ignore_ascii_case("sha1"))
                    .map(|v| v.value.clone());
                let review = self.platform_review.as_ref().filter(|r| !r.data.same_archive)?;
                let binding = self.binding(review);
                let mut recipe = platform_recipe(origin, file.file_id.clone(), sha1, name);
                if let DownloadRecipe::OnlinePack(pack) = &mut recipe { pack.pack.update_from = Some(binding); }
                Some(recipe)
            }
            _ => None,
        }
    }

    fn submit(&mut self, recipe: DownloadRecipe, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.submitting = true;
        self.error = None;
        cx.notify();
        let target = self.target.clone();
        let owner = target.desktop.clone();
        let window = target.window;
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move { target.app.start_download(recipe) })
                .await
                .and_then(|r| r.map_err(|e| e.message));
            match result {
                Ok(receipt) => {
                    let _ = window.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |d, cx| {
                            d.observe_new_job(receipt.task_id, true, cx);
                            let _ = d.send.send(crate::Event::RefreshShelf);
                        });
                    });
                }
                Err(e) => {
                    let _ = view.update(cx, |s, cx| {
                        s.submitting = false;
                        s.error = Some(e);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn local_view(&self, review: &LocalReview, cx: &Context<Self>) -> Div {
        let preview = &review.data;
        let (verdict, detail) = if preview.same_archive {
            ("这是原包的同一份文件".into(), "请选择另一份候选包。".into())
        } else if preview.merge_token.is_some() {
            (
                if preview.deferred.is_empty() { "可在新实例中保留本机改动".into() } else { "可保留本机改动与选择；待核对项保持新版内容".into() },
                preview.merge_note.clone().unwrap_or_else(|| "已核对旧包、本机与候选。原实例与存档保持不动。".into()),
            )
        } else {
            let verdict = if review.conflicts > 0 {
                format!("有 {} 项修改冲突，只能独立试装", review.conflicts)
            } else {
                "只能独立试装".into()
            };
            (
                verdict,
                preview.merge_note.clone().unwrap_or_else(|| {
                    if review.conflicts > 0 {
                        "本机和作者改动了同一项，不能自动选择保留哪一份。".into()
                    } else {
                        "没有可靠的三方依据，不会自动合并。".into()
                    }
                }),
            )
        };
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("pack-update-verdict")
                            .role(Role::Status)
                            .test_support()
                            .aria_label(verdict.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(verdict),
                    )
                    .child(quiet(detail, cx))
                    .child(quiet("比较 Mod、配置、资源包、光影及已支持的脚本和整合包数据。脚本与整合包数据仅比较，存档和其他目录不参与。", cx))
                    .children(
                        preview
                            .game
                            .as_ref()
                            .map(|game| quiet(format!("候选 · Minecraft {game}"), cx)),
                    )
                    .child(quiet(review.path.display().to_string(), cx))
                    .child(quiet("新包中的安装器和内嵌 Mod 可能以你的权限运行，请先核对来源。", cx)),
            )
            .when(
                !preview.same_archive && preview.merge_token.is_some(),
                |d| {
                    d.child(
                        Checkbox::new("carry-pack-edits")
                            .label(if preview.deferred.is_empty() {
                                "迁入可确认的本机改动（不复制存档）"
                            } else {
                                "保留可迁移的改动与选择（不复制存档）"
                            })
                            .checked(self.carry)
                            .disabled(self.busy())
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.carry = *v;
                                cx.notify();
                            })),
                    )
                },
            )
            .when(!preview.same_archive && !preview.addon_offers.is_empty(), |d| {
                d.child(div().font_weight(FontWeight::SEMIBOLD).child("继承附加集合"))
                    .child(quiet("保留所选集合的顺序，不携带它们下面的旧文件或后来的手动编辑。", cx))
                    .children(preview.addon_offers.iter().map(|offer| {
                        let id = offer.id;
                        Checkbox::new(SharedString::from(format!("inherit-addon-{id}")))
                            .label(offer.name.clone())
                            .checked(self.selected_addons.contains(&id))
                            .disabled(self.busy())
                            .on_click(cx.listener(move |s, checked, _, cx| {
                                if *checked { s.selected_addons.insert(id); }
                                else { s.selected_addons.remove(&id); }
                                cx.notify();
                            }))
                    }))
                    .when(!self.selected_addons.is_empty(), |d| d.child(
                        Checkbox::new("inherit-addon-cover")
                            .label("允许覆盖新版同路径文件；已迁入的个人改动仍保留")
                            .checked(self.cover_addons)
                            .disabled(self.busy())
                            .on_click(cx.listener(|s, checked, _, cx| {
                                s.cover_addons = *checked;
                                cx.notify();
                            }))
                    ))
            })
            .children(review.evidence.iter().cloned())
            .when(!preview.same_archive && matches!(self.candidate, Some(Candidate::Local(_))), |d| {
                d.child(
                    Checkbox::new("keep-update-repair-materials")
                        .label("为新实例保留修复材料")
                        .checked(self.keep)
                        .disabled(self.busy())
                        .on_click(cx.listener(|s, v, _, cx| {
                            s.keep = *v;
                            cx.notify();
                        })),
                )
            })
            .child(quiet(review.space.clone(), cx))
    }
}

impl Render for Update {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy();
        let mut body=div().flex().flex_col().gap_3().child(crate::intake::form_target(cx,|s,paths:&ExternalPaths,w,cx|{
            if s.busy() || s.candidate.is_some(){return}
            crate::intake::modal_file(paths,&s.target.files,w,cx,|s,kind,path,w,cx|{
                if s.busy() || s.candidate.is_some(){return}
                if matches!(kind,ylmcl_app::intake::Kind::Pack(_)){s.pick_input(Some(path),cx)}
                else{w.push_notification("请拖入需要核对的整合包。",cx)}
            });
        }));
        if self.reading_origin {
            body = body.child(message(
                "reading-pack-origin",
                "正在读取安装依据…",
                false,
                cx,
            ));
        } else if let Some(e) = &self.origin_error {
            body = body
                .child(message("pack-origin-error", e.clone(), true, cx))
                .child(
                    div().child(
                        Button::new("retry-pack-origin")
                            .outline()
                            .label("重新读取来源")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.read_origin(cx))),
                    ),
                );
        } else if let Some(origin) = &self.origin {
            let platform = match origin.source {
                ResourceSource::Modrinth => "Modrinth",
                ResourceSource::CurseForge => "CurseForge",
            };
            body = body
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("已登记的平台发行"),
                )
                .child(quiet(
                    format!(
                        "{platform} · 项目 {} · 已装文件 {}",
                        origin.project_id, origin.file_id
                    ),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("rebuild-recorded-pack")
                                .outline()
                                .label("从原发行文件重建独立副本")
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(o) = &s.origin {
                                        let recipe = platform_recipe(
                                            o,
                                            o.file_id.clone(),
                                            Some(o.archive_sha1.clone()),
                                            format!("{}（原发行副本）", s.target.instance.name),
                                        );
                                        s.submit(recipe, cx);
                                    }
                                })),
                        )
                        .when(self.target.instance.game_version().is_some(), |d| {
                            d.child(
                                Button::new("load-compatible-pack-files")
                                    .ghost()
                                    .label(if self.loaded {
                                        "继续读取发行文件"
                                    } else {
                                        "查看同项目的适配发行文件"
                                    })
                                    .disabled(busy || self.next_page.is_none())
                                    .on_click(cx.listener(|s, _, _, cx| s.list(cx))),
                            )
                        }),
                );
            if !self.releases.is_empty() {
                body = body.child(
                    div().w_full().max_w(px(470.)).child(
                        picker::Field::new(&self.releases_picker)
                            .accessibility_label("选择要试装的发行文件")
                            .placeholder("选择发行文件…")
                            .disabled(busy),
                    ),
                );
            }
            body = body.children(self.empty_page.as_ref().map(|e| quiet(e.clone(), cx)));
        } else {
            body = body.child(message(
                "pack-origin-local",
                "没有已登记的平台更新源。收到作者或朋友发来的新包，可在这里亲自指定。",
                false,
                cx,
            ));
        }
        body = body.child(
            div().child(
                Button::new("choose-update-archive")
                    .outline()
                    .label("选择本地候选包…")
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
            ),
        );
        if let Some(Candidate::Local(review)) = &self.candidate {
            body = body.child(self.local_view(review, cx));
        }
        if let Some(file) = self.selected_file() {
            if file.availability != AcquisitionAvailability::Supported {
                body = body.child(quiet("来源尚未提供可安装依据，无法提交这个文件。", cx));
            }
            body = body.child(quiet(
                format!("已选：{} · 文件 {}", file.file_name, file.file_id),
                cx,
            ));
        }
        if let Some(review) = &self.platform_review {
            body = body.child(self.local_view(review, cx));
        } else if self.selected_file().is_some_and(|file| file.availability == AcquisitionAvailability::Supported) {
            body = body.child(div().child(
                Button::new("review-platform-pack").outline().label("预览发行文件")
                    .disabled(busy).on_click(cx.listener(|s, _, _, cx| s.review_platform(cx))),
            ));
        }
        if self.candidate.is_some() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("新实例名称")
                    .child(
                        Input::new(&self.name)
                            .id("pack-update-name")
                            .aria_label("新实例名称")
                            .disabled(busy),
                    )
                    .child(quiet(
                        "新包独立安装。完成后可在原实例的「世界」页选择新版作为候选，复制存档试玩。文件差异不能证明兼容。",
                        cx,
                    )),
            );
        }
        body = body
            .children(
                self.checking
                    .map(|m| message("pack-update-checking", m, false, cx)),
            )
            .children(
                self.error
                    .as_ref()
                    .map(|e| message("pack-update-error", e.clone(), true, cx)),
            );
        surface(
            w,
            body,
            actions(cx)
                .child(
                    Button::new("close-pack-update")
                        .ghost()
                        .label("关闭")
                        .disabled(self.submitting)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("install-side-by-side")
                        .primary()
                        .label(if self.submitting {
                            "正在提交任务…"
                        } else {
                            "并排安装所选版本"
                        })
                        .disabled(!self.can_submit(cx))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(recipe) = s.recipe(cx) {
                                s.submit(recipe, cx);
                            }
                        })),
                ),
        )
    }
}

fn reviewed(path: PathBuf, mut data: PackUpdatePreview, space: String, cx: &mut Context<Update>) -> Box<LocalReview> {
    let conflicts = data
        .differences
        .iter()
        .filter(|line| line.action == FileAction::Conflict)
        .count();
    let mut groups = Vec::new();
    if data.compared_paths {
        let title = format!(
            "资源路径 · 新增 {} / 候选缺少 {} / 同路径 {}",
            data.added.len(),
            data.absent.len(),
            data.same_path
        );
        let added = std::mem::take(&mut data.added);
        let absent = std::mem::take(&mut data.absent);
        let mut lines: Vec<_> = added
            .into_iter()
            .map(|p| format!("＋ {p}"))
            .chain(absent.into_iter().map(|p| format!("− {p}")))
            .collect();
        if lines.is_empty() {
            lines.push(
                "两侧列出的路径一致；同路径仍可能有内容差异。".into(),
            );
        }
        groups.extend(evidence("pack-update-paths", title, lines, cx));
    }
    if !data.deferred.is_empty() {
        groups.extend(evidence(
            "pack-update-deferred",
            "暂不迁入 · 新实例保留发行版本",
            data.deferred.iter().map(|item| format!("{} · {}", item.path, item.reason)),
            cx,
        ));
    }
    if !data.transitions.is_empty() {
        groups.extend(evidence(
            "pack-update-lineage",
            "有继承依据的改名 · 不代表兼容",
            data.transitions.iter().map(|item| format!("{} → {} · {}", item.from, item.to, item.evidence)),
            cx,
        ));
    }
    let held: std::collections::BTreeSet<_> = data.deferred.iter().map(|item| item.path.as_str()).collect();
    groups.extend(evidence(
        "pack-update-differences",
        "旧版、本机与候选的内容差异",
        std::mem::take(&mut data.differences)
            .into_iter()
            .map(|v| format!("{} · {}", if held.contains(v.path.as_str()) { "暂不迁入" } else { difference(v.action) }, v.path)),
        cx,
    ));
    groups.extend(evidence(
        "pack-update-hash",
        "候选包指纹",
        [format!("SHA-1 {}", data.binding.candidate_sha1)],
        cx,
    ));
    Box::new(LocalReview { path, data, conflicts, evidence: groups, space })
}

fn platform_recipe(
    origin: &PlatformPackOrigin,
    file_id: String,
    expected_sha1: Option<String>,
    name: String,
) -> DownloadRecipe {
    DownloadRecipe::OnlinePack(OnlinePackDownloadRequest {
        pack: ModpackInstallRequest {
            update_from: None,
            source: origin.source,
            project_id: origin.project_id.clone(),
            file_id,
            expected_sha1,
            name: Some(name),
            java: None,
        },
        installer_java: None,
    })
}

fn difference(action: FileAction) -> &'static str {
    match action {
        FileAction::AuthorAdded => "作者新增",
        FileAction::AuthorRemoved => "作者移除",
        FileAction::AuthorChanged => "作者修改",
        FileAction::PlayerAdded => "保留玩家自添",
        FileAction::PlayerRemoved => "保留玩家删除",
        FileAction::PlayerChanged => "保留玩家修改",
        FileAction::Conflict => "双方修改有冲突",
        FileAction::Unknown => "缺少内容依据",
    }
}
