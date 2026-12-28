use crate::{file_work::FileWork, player::cover_art};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputState, Textarea, TextareaState},
        radio::{Radio, RadioGroup},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::AppService;
use ylmcl_contract::{
    InstanceSummary, VersionCategory, VersionCoverKind, VersionSettingsOverrides,
};

pub(super) enum Published {
    Text {
        name: String,
        description: Option<String>,
        category: Option<VersionCategory>,
        favorite: bool,
    },
    Art(Arc<Image>, Option<Arc<crate::player::covers::Cover>>),
}
impl EventEmitter<Published> for Presentation {}

const CATEGORIES: [Option<VersionCategory>; 3] = [
    None,
    Some(VersionCategory::ModCapable),
    Some(VersionCategory::Vanilla),
];

pub(super) struct Presentation {
    service: Arc<AppService>,
    files: FileWork,
    instance: InstanceSummary,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    caption: Entity<InputState>,
    baseline: Option<VersionSettingsOverrides>,
    favorite: Option<bool>,
    category: Option<VersionCategory>,
    cover: Option<VersionCoverKind>,
    cover_issue: Option<String>,
    opened: bool,
    visited_form: bool,
    busy: bool,
    notice: Option<&'static str>,
    error: Option<String>,
}

/// A collapsed form that has never been edited needs its readback, not its
/// three text widgets and their focus/undo state. Opened forms remain live.
pub(super) struct Bookmark {
    instance: InstanceSummary,
    baseline: Option<VersionSettingsOverrides>,
    favorite: Option<bool>,
    category: Option<VersionCategory>,
    cover: Option<VersionCoverKind>,
    cover_issue: Option<String>,
    notice: Option<&'static str>,
    error: Option<String>,
}

impl Presentation {
    pub(super) fn new(
        service: Arc<AppService>,
        files: FileWork,
        instance: InstanceSummary,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self::mount(service, files, instance, w, cx);
        s.read(w, cx);
        s
    }

    fn mount(
        service: Arc<AppService>,
        files: FileWork,
        instance: InstanceSummary,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            service,
            files,
            instance,
            name: cx.new(|cx| InputState::new(w, cx).placeholder("留空使用原始实例名")),
            description: cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(3)
                    .placeholder("给这份游戏留一句介绍")
            }),
            caption: cx.new(|cx| InputState::new(w, cx).placeholder("留空使用游戏默认信息")),
            baseline: None,
            favorite: None,
            category: None,
            cover: None,
            cover_issue: None,
            opened: false,
            visited_form: false,
            busy: false,
            notice: None,
            error: None,
        }
    }

    pub(super) fn can_bookmark(&self) -> bool {
        !self.visited_form && !self.busy
    }

    pub(super) fn bookmark(&self) -> Bookmark {
        debug_assert!(self.can_bookmark());
        Bookmark {
            instance: self.instance.clone(),
            baseline: self.baseline.clone(),
            favorite: self.favorite,
            category: self.category,
            cover: self.cover,
            cover_issue: self.cover_issue.clone(),
            notice: self.notice,
            error: self.error.clone(),
        }
    }

    pub(super) fn restore(
        bookmark: Bookmark,
        service: Arc<AppService>,
        files: FileWork,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self::mount(service, files, bookmark.instance, w, cx);
        if let Some(settings) = &bookmark.baseline {
            s.restore_fields(settings, w, cx);
        }
        s.baseline = bookmark.baseline;
        s.favorite = bookmark.favorite;
        s.category = bookmark.category;
        s.cover = bookmark.cover;
        s.cover_issue = bookmark.cover_issue;
        s.notice = bookmark.notice;
        s.error = bookmark.error;
        s
    }

    fn read(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.begin(cx) {
            return;
        }
        let service = self.service.clone();
        let id = self.instance.id.clone();
        let job = self.files.run(move || {
            let (response, name) = service.instance_presentation(&id)?;
            Ok::<_, ylmcl_contract::CommandError>((
                response.settings,
                name,
                service.version_cover(&id),
            ))
        });
        let window = w.window_handle();
        cx.spawn(async move |panel, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                panel.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok((settings, name, cover)) => {
                            s.apply_readback(settings, name, w, cx);
                            match cover {
                                Ok(cover) => {
                                    s.cover = Some(cover.kind);
                                    s.cover_issue = None;
                                }
                                Err(e) => {
                                    s.cover = None;
                                    s.cover_issue = Some(e.message);
                                }
                            }
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn apply_readback(
        &mut self,
        settings: VersionSettingsOverrides,
        name: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restore_fields(&settings, w, cx);
        self.favorite = settings.favorite;
        self.category = settings.category;
        cx.emit(Published::Text {
            name,
            description: settings.description.clone(),
            category: settings.category,
            favorite: settings.favorite.unwrap_or(false),
        });
        self.baseline = Some(settings);
    }

    fn restore_fields(&self, settings: &VersionSettingsOverrides, w: &mut Window, cx: &mut App) {
        self.name.update(cx, |i, cx| {
            i.set_value(settings.display_name.clone().unwrap_or_default(), w, cx)
        });
        self.description.update(cx, |i, cx| {
            i.set_value(settings.description.clone().unwrap_or_default(), w, cx)
        });
        self.caption.update(cx, |i, cx| {
            i.set_value(settings.custom_info.clone().unwrap_or_default(), w, cx)
        });
    }

    fn begin(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();
        true
    }

    fn save(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(baseline) = self.baseline.clone() else {
            return;
        };
        let mut next = baseline.clone();
        next.display_name = edited(&baseline.display_name, &self.name.read(cx).value());
        next.description = edited(&baseline.description, &self.description.read(cx).value());
        next.favorite = self.favorite;
        next.category = self.category;
        if !caption_removed(self.instance.game_version()) {
            next.custom_info = edited(&baseline.custom_info, &self.caption.read(cx).value());
        }
        if self.busy || next == baseline || !self.begin(cx) {
            return;
        }
        let service = self.service.clone();
        let id = self.instance.id.clone();
        let job = self
            .files
            .run(move || service.save_instance_presentation(&id, &baseline, &next));
        let window = w.window_handle();
        cx.spawn(async move |panel, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                panel.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok((response, name)) => {
                            s.apply_readback(response.settings, name, w, cx);
                            s.notice = Some("个性化设置已保存。");
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn set_cover(&mut self, pick: bool, cx: &mut Context<Self>) {
        self.cover_source(pick,None,cx)
    }
    pub(super) fn drop_cover(&mut self,path:std::path::PathBuf,cx:&mut Context<Self>){
        self.cover_source(true,Some(path),cx)
    }
    fn cover_source(&mut self,pick:bool,supplied:Option<std::path::PathBuf>,cx:&mut Context<Self>){
        if self.cover == Some(VersionCoverKind::Broken) || !self.begin(cx) {
            return;
        }
        let prompt = pick.then(|| {
            crate::intake::select(cx,supplied,PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择实例封面".into()),
            })
        });
        let service = self.service.clone();
        let instance = self.instance.clone();
        let files = self.files.clone();
        cx.spawn(async move |panel, cx| {
            let result = async {
                let source = if let Some(prompt) = prompt {
                    let Some(path) = prompt.await?.and_then(|paths| paths.into_iter().next())
                    else {
                        return Ok(None);
                    };
                    Some(path)
                } else {
                    None
                };
                files
                    .run(move || write_cover(&service, &instance, source))
                    .await?
                    .map(Some)
            }
            .await;
            let _ = panel.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(CoverUpdate { kind, art })) => {
                        s.cover = Some(kind);
                        s.cover_issue = None;
                        s.notice = Some(if pick {
                            "封面已更换。"
                        } else {
                            "已恢复自动封面。"
                        });
                        match art {
                            Ok((art, cover)) => cx.emit(Published::Art(art, cover)),
                            Err(e) => {
                                s.cover_issue = Some(format!("封面已保存，但暂时无法显示：{e}"))
                            }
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

    fn form(&self, cx: &Context<Self>) -> Div {
        let mute = cx.theme().muted_foreground;
        let rule = cx.theme().border;
        let caption_removed = caption_removed(self.instance.game_version());
        let broken = self.cover == Some(VersionCoverKind::Broken);
        let custom = self.cover == Some(VersionCoverKind::CustomImage);
        let helper = |label| div().text_sm().text_color(mute).child(label);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .border_t_1()
            .border_color(rule)
            .pt_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("封面"))
                    .child(helper(if broken {
                        "版本文件有异常，暂时保留诊断图标。"
                    } else if custom {
                        "正在使用自选封面，只影响启动器中的展示。"
                    } else {
                        "自动使用整合包图案或加载器图标。支持 PNG、JPEG、WebP 和 GIF。"
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("choose-instance-cover")
                                    .outline()
                                    .label(if custom {
                                        "更换封面…"
                                    } else {
                                        "选择图片…"
                                    })
                                    .disabled(self.busy || broken)
                                    .on_click(cx.listener(|s, _, _, cx| s.set_cover(true, cx))),
                            )
                            .when(custom, |d| {
                                d.child(
                                    Button::new("restore-instance-cover")
                                        .ghost()
                                        .label("恢复自动")
                                        .disabled(self.busy)
                                        .on_click(
                                            cx.listener(|s, _, _, cx| s.set_cover(false, cx)),
                                        ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("显示名称"))
                    .child(
                        Input::new(&self.name)
                            .id("presentation-name")
                            .aria_label("显示名称")
                            .disabled(self.busy),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("实例简介"))
                    .child(
                        div().id("presentation-description").test_support().child(
                            Textarea::new(&self.description)
                                .aria_label("实例简介")
                                .disabled(self.busy),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("实例库分类"))
                    .child(
                        RadioGroup::new("instance-category")
                            .children([
                                Radio::new("category-auto").label("自动"),
                                Radio::new("category-mods").label("可安装 Mod"),
                                Radio::new("category-vanilla").label("原版"),
                            ])
                            .selected_index(CATEGORIES.iter().position(|c| *c == self.category))
                            .disabled(self.busy || broken)
                            .on_change(cx.listener(|s, index, _, cx| {
                                s.category = CATEGORIES[*index];
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("instance-favorite")
                            .label("在实例库中收藏")
                            .checked(self.favorite == Some(true))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, value: &bool, _, cx| {
                                s.favorite = value.then_some(true);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .border_t_1()
                    .border_color(rule)
                    .pt_4()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("游戏内版本信息"),
                    )
                    .child(helper(if caption_removed {
                        "此版本的 Minecraft 客户端已移除自定义版本信息。"
                    } else {
                        "支持的版本会在游戏主菜单左下角和 F3 调试信息中显示。"
                    }))
                    .when(!caption_removed, |d| {
                        d.child(
                            Input::new(&self.caption)
                                .id("presentation-caption")
                                .aria_label("游戏内版本信息")
                                .disabled(self.busy),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("presentation-reload")
                            .ghost()
                            .label("放弃改动并重读")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| s.read(w, cx))),
                    )
                    .child(
                        Button::new("presentation-save")
                            .primary()
                            .label("保存个性化")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                    ),
            )
    }
}
impl Render for Presentation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w_full()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("个性化"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("封面、介绍、收藏与分类"),
                            ),
                    )
                    .child(
                        Button::new("toggle-instance-presentation")
                            .outline()
                            .aria_expanded(self.opened)
                            .icon(crate::ui::icon(if self.opened {
                                gpui_kit::assets::IconName::ChevronDown
                            } else {
                                gpui_kit::assets::IconName::Pencil
                            }))
                            .label(if self.opened { "收起" } else { "编辑…" })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.opened = !s.opened;
                                s.visited_form = true;
                                cx.notify();
                            })),
                    ),
            )
            .when(self.opened, |d| {
                if self.baseline.is_some() {
                    d.child(self.form(cx))
                } else if self.busy {
                    d.child("正在读取实例设置…")
                } else {
                    d.child(
                        Button::new("presentation-read")
                            .outline()
                            .label("重新读取实例设置")
                            .on_click(cx.listener(|s, _, w, cx| s.read(w, cx))),
                    )
                }
            })
            .children(self.notice.map(|s| {
                div()
                    .id("presentation-notice")
                    .role(Role::Status)
                    .aria_label(s)
                    .test_support()
                    .text_sm()
                    .child(s)
            }))
            .children(
                [
                    ("presentation-error", &self.error),
                    ("presentation-cover-error", &self.cover_issue),
                ]
                .into_iter()
                .filter_map(|(id, error)| {
                    error.as_ref().map(|e| {
                        div()
                            .id(id)
                            .role(Role::Alert)
                            .aria_label(e.clone())
                            .test_support()
                            .text_sm()
                            .text_color(theme.danger)
                            .child(e.clone())
                    })
                }),
            )
    }
}

fn edited(previous: &Option<String>, raw: &str) -> Option<String> {
    if previous.as_deref().unwrap_or_default() == raw {
        return previous.clone();
    }
    let raw = raw.trim();
    (!raw.is_empty()).then(|| raw.to_owned())
}

// Same compatibility rule as the legacy overview; settings remain intact
// if this instance later switches back to a version that supports the label.
fn caption_removed(game_version: Option<&str>) -> bool {
    game_version
        .and_then(|v| v.split_once('.'))
        .and_then(|(major, _)| major.parse::<u8>().ok())
        .is_some_and(|major| (26..100).contains(&major))
}

struct CoverUpdate {
    kind: VersionCoverKind,
    art: Result<crate::player::Poster, String>,
}

fn write_cover(
    service: &Arc<AppService>,
    instance: &InstanceSummary,
    path: Option<PathBuf>,
) -> Result<CoverUpdate, String> {
    service
        .set_version_cover(&instance.id, path.as_deref())
        .map_err(|e| e.message)?;
    let cover = service
        .version_cover(&instance.id)
        .map_err(|e| format!("封面已保存，但暂时无法确认：{}", e.message))?;
    let kind = cover.kind;
    // Preserve immediate feedback on an explicit change, but do not keep
    // the full compressed payload in the instance or its navigation history.
    let art = cover.image_path.as_ref()
        .map(|path| service.read_version_cover(&instance.id, path).map(|_| ()).map_err(|e| e.message))
        .transpose()
        .map(|_| cover_art(service, instance, cover));
    Ok(CoverUpdate { kind, art })
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
