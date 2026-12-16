use super::*;
use gpui_kit::component::{
    Disableable,
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use ylmcl_app::addons::{AddonEdit, AddonPreview, AddonRequest, AddonSummary, LocalAddonSource};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Revise(u64),
    Replace(u64),
    Withdraw(u64),
    Remove(u64),
    Reuse,
}

/// A recognized resource or shader pack has an unambiguous proposed
/// destination. The underlying conflict review remains the same.
#[derive(Clone, Copy)]
enum SimplePack {
    Resource,
    Shader,
}
impl SimplePack {
    fn label(self) -> &'static str {
        match self {
            Self::Resource => "资源包",
            Self::Shader => "光影包",
        }
    }
    fn enable_hint(self) -> &'static str {
        match self {
            Self::Resource => "启动游戏后，在「选项 → 资源包」中启用。",
            Self::Shader => "进入游戏后，在光影设置中启用。需要这份游戏已装有兼容的光影加载器。",
        }
    }
}
struct Review {
    request: AddonRequest,
    preview: AddonPreview,
    details: Vec<Entity<Evidence>>,
}

pub(super) struct Addons {
    target: Target,
    name: Entity<InputState>,
    mapping: Entity<InputState>,
    _inputs: [Subscription; 2],
    layers: Vec<AddonSummary>,
    sources: Vec<InstanceSummary>,
    reuse_source: Option<String>,
    source_layers: Vec<AddonSummary>,
    reuse_ids: std::collections::BTreeSet<u64>,
    mode: Mode,
    source: Option<PathBuf>,
    simple: Option<SimplePack>,
    pack_focus: FocusHandle,
    expand: bool,
    cover: bool,
    together: bool,
    checking: bool,
    committing: bool,
    review: Option<Review>,
    notice: Option<String>,
    error: Option<String>,
}

impl Addons {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("例如：任务书汉化"));
        let mapping = cx.new(|cx| InputState::new(w, cx));
        let inputs = [&name, &mapping].map(|field| {
            cx.subscribe(field, |s: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    s.review = None;
                    cx.notify();
                }
            })
        });
        let mut result = Self {
            target,
            name,
            mapping,
            _inputs: inputs,
            layers: Vec::new(),
            sources: Vec::new(),
            reuse_source: None,
            source_layers: Vec::new(),
            reuse_ids: Default::default(),
            mode: Mode::Install,
            source: None,
            simple: None,
            pack_focus: cx.focus_handle(),
            expand: true,
            cover: false,
            together: false,
            checking: false,
            committing: false,
            review: None,
            notice: None,
            error: None,
        };
        result.refresh(cx);
        result
    }

    pub(super) fn receive(
        &mut self,
        path: PathBuf,
        kind: ylmcl_app::intake::Kind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ylmcl_app::intake::Kind;
        let leaf = path.file_name().unwrap_or_default().to_string_lossy();
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let destination = match kind {
            Kind::Shaders => format!("shaderpacks/{leaf}"),
            Kind::ResourcePack => format!("resourcepacks/{leaf}"),
            _ => String::new(),
        };
        self.expand = destination.is_empty()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
        self.simple = match kind {
            Kind::ResourcePack => Some(SimplePack::Resource),
            Kind::Shaders => Some(SimplePack::Shader),
            _ => None,
        };
        self.source = Some(path);
        self.name.update(cx, |i, cx| i.set_value(name, w, cx));
        self.mapping
            .update(cx, |i, cx| i.set_value(destination, w, cx));
        if self.simple.is_some() && !self.busy() {
            self.preview(cx);
        }
        cx.notify();
    }

    pub(super) fn committing(&self) -> bool {
        self.committing
    }

    #[cfg(test)]
    pub(super) fn fixture_name(&mut self, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |input, cx| input.set_value(value, w, cx));
    }

    fn busy(&self) -> bool {
        self.checking || self.committing
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.checking = true;
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .addons(&target.instance.id)
                        .await
                        .map_err(|err| err.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(rows) => {
                        s.layers = rows;
                        if s.simple.is_some() && s.source.is_some() {
                            s.preview(cx);
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_mode(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.mode = mode;
        self.reuse_source = None;
        self.reuse_ids.clear();
        self.source_layers.clear();
        self.source = None;
        self.cover = false;
        self.review = None;
        self.error = None;
        self.notice = None;
        self.mapping
            .update(cx, |input, cx| input.set_value("", w, cx));
        cx.notify();
    }

    fn open_reuse(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.set_mode(Mode::Reuse, w, cx);
        let target = self.target.clone();
        self.checking = true;
        self.sources.clear();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run(move || {
                    target
                        .app
                        .list_instances()
                        .map(|r| {
                            r.instances
                                .into_iter()
                                .filter(|row| row.id != target.instance.id)
                                .collect()
                        })
                        .map_err(|e| e.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(sources) => s.sources = sources,
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_source(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let target = self.target.clone();
        self.checking = true;
        self.reuse_source = Some(id.clone());
        self.reuse_ids.clear();
        self.source_layers.clear();
        self.review = None;
        self.cover = false;
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move { target.app.addons(&id).await.map_err(|e| e.message) })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(layers) => s.source_layers = layers,
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_layer(&mut self, layer: u64, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.checking = true;
        self.error = None;
        self.notice = None;
        let target = self.target.clone();
        let directory = target
            .instance
            .game_dir
            .parent()
            .unwrap_or(&target.instance.game_dir);
        let dialog = cx.prompt_for_new_path(directory, Some("YLMCL-附加集合.zip"));
        cx.notify();
        cx.spawn(async move |view, cx| {
            let choice = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let result = match choice {
                Ok(Some(path)) => target
                    .files
                    .run_async(async move {
                        target
                            .app
                            .export_addon(&target.instance.id, layer, path)
                            .await
                            .map_err(|e| e.message)
                    })
                    .await
                    .and_then(|r| r)
                    .map(|_| true),
                Ok(None) => Ok(false),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(true) => s.notice = Some("已导出该集合的原始成员。".into()),
                    Ok(false) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, directories: bool, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(
                if directories {
                    "选择附加内容目录"
                } else {
                    "选择附加内容文件"
                }
                .into(),
            ),
        });
        self.checking = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            s.expand = path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                                && !directories;
                            s.source = Some(path);
                            s.review = None;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pack_preview(&self, pack: SimplePack, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let busy = self.busy();
        let game = &self.target.instance;
        let filename = self
            .source
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.name.read(cx).value().to_string());
        let saved = self.notice.is_some() && self.source.is_none();
        let mut body = crate::ui::column().gap_3().child(
            crate::ui::row()
                .bg(t.secondary)
                .rounded(px(12.))
                .p_3()
                .gap_3()
                .child(
                    crate::ui::icon(if saved {
                        assets::IconName::Check
                    } else {
                        assets::IconName::Package
                    })
                    .size(px(24.))
                    .text_color(t.primary),
                )
                .child(
                    crate::ui::column()
                        .flex_1()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(if saved {
                                    format!("已添加 {filename}")
                                } else {
                                    filename
                                }),
                        )
                        .child(
                            crate::ui::note(
                                format!("{}  ·  {}", game.name, crate::player::subtitle(game)),
                                cx,
                            )
                            .truncate(),
                        ),
                )
                .child(crate::ui::tag(pack.label(), t.primary)),
        );
        if saved {
            return surface(
                w,
                body.child(message("addon-result", pack.enable_hint(), false, cx))
                    .child(quiet("若要移除，请打开这份游戏的「概览 → 附加内容」。", cx)),
                actions(cx).child(
                    Button::new("close-added-pack")
                        .track_focus(&self.pack_focus)
                        .primary()
                        .label("完成")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                ),
            );
        }

        if self.checking {
            body = body.child(quiet("正在检查文件和已有内容…", cx));
        }
        if let Some(result) = &self.review {
            let r = &result.preview;
            let single = r.write.len() == 1
                && r.remove.is_empty()
                && r.preserved.is_empty()
                && r.overlap.is_empty();
            let summary = if single {
                format!(
                    "会复制到这份游戏的{}文件夹，原文件保留在原处。",
                    pack.label()
                )
            } else if r.remove.is_empty() && r.preserved.is_empty() {
                if r.write.is_empty() && r.overlap.is_empty() {
                    "没有需要写入的新文件。".to_string()
                } else {
                    format!("将写入 {} 个文件。", r.write.len())
                }
            } else {
                format!(
                    "将写入 {} 个文件，移除 {} 个，保留 {} 处本机改动。",
                    r.write.len(),
                    r.remove.len(),
                    r.preserved.len()
                )
            };
            body = body.child(message("simple-pack-review", summary, false, cx));
            if !r.overlap.is_empty() {
                body = body.child(
                    Checkbox::new("addon-allow-cover")
                        .label(format!(
                            "有 {} 个文件重名。使用新文件，并保留原件以便撤销。",
                            r.overlap.len()
                        ))
                        .checked(self.cover)
                        .disabled(busy)
                        .on_click(cx.listener(|s, on, _, cx| {
                            s.cover = *on;
                            s.preview(cx)
                        })),
                );
            }
            if r.group_blocked {
                body = body.child(quiet(
                    "已有本机改动，本次暂不能整体添加。请在更多选项里查看详情。",
                    cx,
                ))
            }
            if !single {
                body = body.children(result.details.iter().cloned());
            }
        }
        if let Some(e) = &self.error {
            body = body.child(message("addon-error", e.clone(), true, cx));
        }
        body = body.child(quiet(pack.enable_hint(), cx));
        let available = self
            .review
            .as_ref()
            .is_some_and(|r| r.preview.token.is_some());
        surface(
            w,
            body,
            actions(cx)
                .child(
                    Button::new("addon-customize")
                        .ghost()
                        .label("更多选项")
                        .tooltip("查看目标路径，调整名称、压缩包处理方式和文件冲突规则。")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, w, cx| {
                            let f = s.name.read(cx).focus_handle(cx);
                            w.defer(cx, move |w, cx| f.focus(w, cx));
                            s.simple = None;
                            s.review = None;
                            s.cover = false;
                            cx.notify()
                        })),
                )
                .child(div().flex_1())
                .child(
                    Button::new("cancel-add-pack")
                        .track_focus(&self.pack_focus)
                        .ghost()
                        .label("取消")
                        .disabled(self.committing)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .when(self.error.is_some(), |d| {
                    d.child(
                        Button::new("addon-preview")
                            .outline()
                            .label("重新检查")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.preview(cx))),
                    )
                })
                .child(
                    Button::new("addon-apply")
                        .primary()
                        .label(if self.committing {
                            "正在添加…".into()
                        } else {
                            format!("添加{}", pack.label())
                        })
                        .disabled(busy || !available)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.pack_focus.focus(w, cx);
                            s.apply(cx)
                        })),
                ),
        )
    }

    fn request(&self, cx: &App) -> Option<AddonRequest> {
        let source = || {
            Some(LocalAddonSource {
                path: self.source.clone()?,
                target: self.mapping.read(cx).value().to_string(),
                unpack_zip: self.expand,
            })
        };
        let edit = match self.mode {
            Mode::Install => {
                let name = self.name.read(cx).value().trim().to_owned();
                if name.is_empty() {
                    return None;
                }
                AddonEdit::Install {
                    name,
                    source: source()?,
                }
            }
            Mode::Replace(id) => AddonEdit::Replace {
                id,
                source: source()?,
            },
            Mode::Revise(id) => AddonEdit::Revise {
                id,
                incoming: Some(source()?),
                withdraw: Vec::new(),
            },
            Mode::Withdraw(id) => {
                let path = self.mapping.read(cx).value().trim().to_owned();
                if path.is_empty() {
                    return None;
                }
                AddonEdit::Revise {
                    id,
                    incoming: None,
                    withdraw: vec![path],
                }
            }
            Mode::Remove(id) => AddonEdit::Remove { id },
            Mode::Reuse if !self.reuse_ids.is_empty() => AddonEdit::Reuse {
                source_instance: self.reuse_source.clone()?,
                ids: self.reuse_ids.iter().copied().collect(),
            },
            Mode::Reuse => return None,
        };
        Some(AddonRequest {
            edit,
            cover: self.cover,
            together: self.together,
        })
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(req) = self.request(cx) else { return };
        let target = self.target.clone();
        self.checking = true;
        self.review = None;
        self.notice = None;
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let copy = req.clone();
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .preview_addon(&target.instance.id, copy)
                        .await
                        .map_err(|err| err.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                match result {
                    Ok(preview) => {
                        // The user may still be typing while the check is running.
                        if s.request(cx).as_ref() == Some(&req) {
                            let details = [
                                evidence(
                                    "addon-preview-writes",
                                    "写入",
                                    preview.write.iter().cloned(),
                                    cx,
                                ),
                                evidence(
                                    "addon-preview-removals",
                                    "移除",
                                    preview.remove.iter().cloned(),
                                    cx,
                                ),
                                evidence(
                                    "addon-preview-overlaps",
                                    "同路径覆盖",
                                    preview.overlap.iter().cloned(),
                                    cx,
                                ),
                                evidence(
                                    "addon-preview-preserved",
                                    "保留本机改动",
                                    preview.preserved.iter().cloned(),
                                    cx,
                                ),
                            ]
                            .into_iter()
                            .flatten()
                            .collect();
                            s.review = Some(Review {
                                request: req,
                                preview,
                                details,
                            });
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(review) = self.review.take() else {
            return;
        };
        let Some(token) = review.preview.token else {
            return;
        };
        let req = review.request;
        self.committing = true;
        self.error = None;
        let target = self.target.clone();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .apply_addon(&target.instance.id, req, token)
                        .await
                        .map_err(|err| err.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.committing = false;
                match result {
                    Ok(rows) => {
                        s.layers = rows;
                        s.mode = Mode::Install;
                        s.notice = Some("已更新此实例的附加内容。".into());
                        s.source = None;
                        s.cover = false;
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Addons {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(kind) = self.simple {
            return self.pack_preview(kind, w, cx);
        }
        let busy = self.busy();
        let source_needed = matches!(
            self.mode,
            Mode::Install | Mode::Revise(_) | Mode::Replace(_)
        );
        let active = match self.mode {
            Mode::Install | Mode::Reuse => None,
            Mode::Remove(id) | Mode::Revise(id) | Mode::Replace(id) | Mode::Withdraw(id) => {
                self.layers.iter().find(|l| l.id == id)
            }
        };
        let title = match self.mode {
            Mode::Install => "新建附加集合",
            Mode::Revise(_) => "增量更新",
            Mode::Replace(_) => "完整替换",
            Mode::Withdraw(_) => "撤销指定路径",
            Mode::Remove(_) => "撤销整个集合",
            Mode::Reuse => "从其他实例复用",
        };
        let body = div().flex().flex_col().gap_3()
            .child(crate::intake::form_target(cx,|s,paths:&ExternalPaths,w,cx|{
                if s.busy()||s.source.is_some()||!matches!(s.mode,Mode::Install|Mode::Revise(_)|Mode::Replace(_)){return}
                let mode=s.mode;
                crate::intake::modal_file(paths,&s.target.files,w,cx,move|s,k,path,w,cx|{
                    use ylmcl_app::intake::Kind;
                    if s.busy()||s.mode!=mode||s.source.is_some(){return}
                    if matches!(k,Kind::Suite|Kind::Material|Kind::Server|Kind::Game|Kind::Instance){
                        w.push_notification("请关闭附加内容窗口后拖入此项。",cx);
                        return;
                    }
                    if s.mode==Mode::Install && s.name.read(cx).value().is_empty() && s.mapping.read(cx).value().is_empty(){
                        s.receive(path,k,w,cx)
                    }else{
                        s.expand=matches!(k,Kind::Addons|Kind::Archive)&&path.extension().is_some_and(|e|e.eq_ignore_ascii_case("zip"));
                        s.source=Some(path);
                        s.review=None;
                        cx.notify()
                    }
                });
            }))
            .child(quiet("集合越靠上，重叠文件的优先级越高。游戏仍读写普通文件；撤销不覆盖你后来编辑过的内容。", cx))
            .when(self.mode != Mode::Reuse, |d| d.child(
                Button::new("addon-reuse").outline().label("从其他实例复用").disabled(busy)
                    .on_click(cx.listener(|s, _, w, cx| s.open_reuse(w, cx)))))
            .children(self.layers.iter().map(|layer| {
                let id = layer.id;
                div().flex().flex_col().gap_1()
                    .child(format!("{} · {} 项生效 / {} 项", layer.name, layer.deployed, layer.members.len()))
                    .child(div().flex().flex_wrap().gap_2().children([
                        ("更新", Mode::Revise(id)), ("完整替换", Mode::Replace(id)),
                        ("撤销路径", Mode::Withdraw(id)), ("撤销集合", Mode::Remove(id)),
                    ].into_iter().map(|(label, mode)| {
                        Button::new(SharedString::from(format!("addon-{label}-{id}")))
                            .outline().label(label).disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| s.set_mode(mode, w, cx)))
                    })).child(Button::new(SharedString::from(format!("addon-export-{id}")))
                        .ghost().label("导出 ZIP").disabled(busy)
                        .on_click(cx.listener(move |s, _, _, cx| s.export_layer(id, cx)))))
            }))
            .when(self.mode != Mode::Install, |d| d.child(Button::new("addon-new")
                .ghost().label("新建附加集合").disabled(busy)
                .on_click(cx.listener(|s, _, w, cx| s.set_mode(Mode::Install, w, cx)))))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(match active {
                Some(l) => format!("{} · {title}", l.name),
                None => title.into(),
            }))
            .when(self.mode == Mode::Reuse, |d| {
                d.when(self.sources.is_empty() && !busy, |d| d.child(quiet("没有其他可选择的实例。", cx)))
                    .children(self.sources.iter().map(|source| {
                        let id = source.id.clone();
                        Button::new(SharedString::from(format!("addon-source-{id}")))
                            .outline().label(source.name.clone()).disabled(busy || self.reuse_source.as_ref() == Some(&id))
                            .on_click(cx.listener(move |s, _, _, cx| s.pick_source(id.clone(), cx)))
                    }))
                    .when(self.reuse_source.is_some() && self.source_layers.is_empty() && !busy, |d| d.child(quiet("此实例没有可复用的附加集合。", cx)))
                    .children(self.source_layers.iter().map(|l| {
                        let id = l.id;
                        Checkbox::new(SharedString::from(format!("addon-reuse-layer-{id}")))
                            .label(format!("{} · {} 项", l.name, l.members.len()))
                            .checked(self.reuse_ids.contains(&id)).disabled(busy)
                            .on_click(cx.listener(move |s, checked, _, cx| {
                                if *checked { s.reuse_ids.insert(id); } else { s.reuse_ids.remove(&id); }
                                s.review = None;
                                s.cover = false;
                                cx.notify();
                            }))
                    }))
            })
            .when(self.mode == Mode::Install, |d| d.child(quiet("集合名称", cx)).child(Input::new(&self.name)))
            .when(source_needed, |d| d
                .child(div().flex().gap_2()
                    .child(Button::new("addon-pick-file").outline().label("选择文件").disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.choose(false, cx))))
                    .child(Button::new("addon-pick-directory").outline().label("选择目录").disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.choose(true, cx)))))
                .children(self.source.as_ref().map(|p| quiet(p.display().to_string(), cx)))
                .when(self.source.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))), |d| {
                    d.child(Checkbox::new("addon-expand-zip").label("展开 ZIP；不选则作为一个文件安装")
                        .checked(self.expand).disabled(busy)
                        .on_click(cx.listener(|s, v, _, cx| { s.expand = *v; s.review = None; cx.notify(); })))
                })
                .child(quiet("目标（可留空）：单文件填写相对文件名，目录或展开 ZIP 填写目标目录。", cx))
                .child(Input::new(&self.mapping)))
            .when(matches!(self.mode, Mode::Withdraw(_)), |d| d
                .child(quiet("填写本集合要撤销的相对文件路径或子目录。", cx))
                .child(Input::new(&self.mapping))
                .children(active.into_iter().flat_map(|l| l.members.iter().take(12)).map(|p| quiet(p.clone(), cx))))
            .child(Checkbox::new("addon-apply-together")
                .label("整组变更：遇到本机改动时不做部分更新")
                .checked(self.together)
                .disabled(busy)
                .on_click(cx.listener(|s, value, _, cx| { s.together = *value; s.review = None; cx.notify(); })))
            .children(self.review.as_ref().map(|result| {
                let review = &result.preview;
                let mut d = div().flex().flex_col().gap_1().child(format!(
                    "写入 {} · 移除 {} · 保留本机 {}",
                    review.write.len(), review.remove.len(), review.preserved.len()
                ));
                if !review.overlap.is_empty() {
                    d = d.child(quiet(format!("{} 项与已有文件重叠", review.overlap.len()), cx))
                        .child(Checkbox::new("addon-allow-cover").label("允许本次覆盖；原内容仍作为下层保留")
                            .checked(self.cover).disabled(busy)
                            .on_click(cx.listener(|s, v, _, cx| { s.cover = *v; s.preview(cx); })));
                }
                if review.group_blocked {
                    d = d.child(quiet("检测到本机改动，整组变更暂不能应用。", cx));
                }
                d.children(result.details.iter().cloned())
            }))
            .children(self.notice.as_ref().map(|s| message("addon-result", s.clone(), false, cx)))
            .children(self.error.as_ref().map(|s| message("addon-error", s.clone(), true, cx)));
        surface(
            w,
            body,
            actions(cx)
                .child(
                    Button::new("addon-preview")
                        .outline()
                        .label(if self.checking {
                            "正在核对…"
                        } else {
                            "预览变更"
                        })
                        .disabled(busy || self.request(cx).is_none())
                        .on_click(cx.listener(|s, _, _, cx| s.preview(cx))),
                )
                .child(
                    Button::new("addon-apply")
                        .primary()
                        .label(if self.committing {
                            "正在应用…"
                        } else {
                            "应用变更"
                        })
                        .disabled(
                            busy || !self
                                .review
                                .as_ref()
                                .is_some_and(|r| r.preview.token.is_some()),
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.apply(cx))),
                ),
        )
    }
}
