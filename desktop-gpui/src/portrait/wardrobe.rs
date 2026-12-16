use super::Portrait;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    *,
};
use std::{io::Read, time::Instant};
use ylmcl_contract::{AppearanceTarget, SkinModel, UpdateAppearanceRequest};

impl Portrait {
    pub fn open_wardrobe(&mut self, cx: &mut Context<Self>) {
        self.stop_outside();
        self.options_open = Default::default();
        self.history_open = Default::default();
        self.wardrobe = true;
        self.drag = None;
        self.reset = None;
        self.yaw = 0.;
        self.pitch = -8.;
        self.layers = true;
        self.model_slim = self.skin.as_ref().is_some_and(|s| s.slim);
        self.notice = None;
        self.switch_camera(cx)
    }
    pub fn close_wardrobe(&mut self, cx: &mut Context<Self>) {
        self.wardrobe = false;
        self.worker = None;
        #[cfg(windows)]
        {
            self.native = None;
        }
        self.reset = None;
        self.drag = None;
        self.switch_camera(cx)
    }
    fn switch_camera(&mut self, cx: &mut Context<Self>) {
        self.desired = None;
        self.painted = None;
        if let Some(old) = self.frame.take() {
            super::retire_image(old, cx)
        }
        // A modal may be opened before the identity read has completed.
        cx.notify()
    }
    fn reset_pose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        if cx.reduce_motion() {
            self.yaw = 0.;
            self.pitch = -8.;
            self.reset = None;
            cx.notify();
            return;
        }
        self.reset = Some((
            Instant::now(),
            (self.yaw + 180.).rem_euclid(360.) - 180.,
            self.pitch,
        ));
        self.animate_reset(window, cx)
    }
    fn animate_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((start, yaw, pitch)) = self.reset else {
            return;
        };
        let t = (start.elapsed().as_secs_f32() / 0.17).min(1.);
        self.yaw = yaw * (1. - t).powi(3);
        self.pitch = -8. + (pitch + 8.) * (1. - t).powi(3);
        cx.notify();
        if t < 1. {
            let view = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _ = view.update(cx, |v, cx| {
                    if v.reset.is_some_and(|r| r.0 == start) {
                        v.animate_reset(window, cx)
                    }
                });
            });
        } else {
            self.reset = None
        }
    }
    pub(crate) fn drop_identity(&self) -> Option<(AppearanceTarget, bool)> {
        let target = self.target.clone()?;
        let offline =
            !matches!(&target,AppearanceTarget::Account(id) if !id.starts_with("offline-"));
        (!self.saving && !self.picker_open && self.skin.is_some()).then_some((target, offline))
    }
    pub(crate) fn receive_skin(
        &mut self,
        expected: &AppearanceTarget,
        path: std::path::PathBuf,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        if self.target.as_ref() != Some(expected)
            || !self.wardrobe
            || self.saving
            || self.picker_open
        {
            self.notice = Some("身份已变化或正在保存，未更换皮肤。".into());
            cx.notify();
            return;
        }
        self.save(Some(path), preview, cx);
    }

    fn choose_png(&mut self, preview: bool, cx: &mut Context<Self>) {
        if self.saving || self.picker_open {
            return;
        }
        let Some(target) = self.target.clone() else {
            return;
        };
        self.picker_open = true;
        let revision = self.revision;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Minecraft 皮肤 PNG".into()),
        });
        cx.spawn(async move |entity, cx| {
            let path = prompt
                .await
                .map_err(|_| "文件选择器已关闭".to_owned())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = entity.update(cx, |s, cx| {
                s.picker_open = false;
                cx.notify();
                if !s.wardrobe || s.revision != revision || s.target.as_ref() != Some(&target) {
                    return;
                }
                match path {
                    Ok(Some(mut paths)) => {
                        if let Some(path) = paths.pop() {
                            s.save(Some(path), preview, cx)
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        s.notice = Some(e);
                        cx.notify()
                    }
                }
            });
        })
        .detach()
    }
    fn save(&mut self, path: Option<std::path::PathBuf>, preview: bool, cx: &mut Context<Self>) {
        let Some(target) = self.target.clone() else {
            return;
        };
        if self.saving
            || !preview
                && matches!(&target, AppearanceTarget::Account(id) if !id.starts_with("offline-"))
        {
            return;
        }
        self.saving = true;
        self.notice = None;
        cx.notify();
        let owner = target.clone();
        let service = self.service.clone();
        let slim = self.model_slim;
        let task = self.runtime.spawn_blocking(move || {
            let png = path
                .map(|path| -> Result<Vec<u8>, String> {
                    if !std::fs::metadata(&path)
                        .map_err(|e| e.to_string())?
                        .is_file()
                    {
                        return Err("请选择 PNG 图片文件".into());
                    }
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)
                        .map_err(|e| e.to_string())?
                        .take(256 * 1024 + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    if bytes.len() > 256 * 1024 {
                        return Err("皮肤文件不能超过 256 KB".into());
                    }
                    let pixels = super::skin::decode(&bytes, slim)?;
                    let mut out = std::io::Cursor::new(Vec::new());
                    pixels
                        .write_to(&mut out, image::ImageFormat::Png)
                        .map_err(|e| e.to_string())?;
                    Ok(out.into_inner())
                })
                .transpose()?;
            service
                .update_local_appearance(
                    UpdateAppearanceRequest {
                        target,
                        model: if slim {
                            SkinModel::Slim
                        } else {
                            SkinModel::Classic
                        },
                        png,
                    },
                    preview,
                )
                .map(|_| ())
                .map_err(|e| e.message)
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = entity.update(cx, |s, cx| {
                s.saving = false;
                if s.target.as_ref() == Some(&owner) {
                    match result {
                        Ok(()) => {
                            s.notice = Some("外观已保存".into());
                            s.read_skin(cx)
                        }
                        Err(e) => s.notice = Some(e),
                    }
                }
                cx.notify();
            });
        })
        .detach()
    }

    fn set_preview(&mut self, value: bool, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(target) = self.target.clone() else {
            return;
        };
        self.saving = true;
        let data = self.data.clone();
        let owner = target.clone();
        let task = self
            .runtime
            .spawn_blocking(move || super::preferences::set(&data, &target, value));
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.saving = false;
                if s.target.as_ref() == Some(&owner) {
                    match result {
                        Ok(()) => s.read_skin(cx),
                        Err(e) => s.notice = Some(e),
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn load_history(&mut self, write: Option<bool>, cx: &mut Context<Self>) {
        self.history_seq += 1;
        let seq = self.history_seq;
        self.history_value = None;
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            if let Some(v) = write {
                svc.set_skin_history_retention(v)?;
            }
            svc.skin_history_retention()
        });
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                if s.history_seq == seq {
                    match r {
                        Ok(v) => s.history_value = Some(v),
                        Err(e) => s.notice = Some(e),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn wardrobe_view(&self, preview: Div, window: &Window, cx: &Context<Self>) -> Div {
        let skin = self.skin.as_deref();
        let name = skin.map(|s| s.name.as_str()).unwrap_or("读取身份…");
        let online = matches!(&self.target,Some(AppearanceTarget::Account(id)) if !id.starts_with("offline-"));
        let orbit = div()
            .w_full()
            .h(px(
                (f32::from(window.viewport_size().height) * 0.36).clamp(200., 350.)
            ))
            .id("orbit")
            .role(Role::Group)
            .aria_label(match self.painted.map(|p| p.camera) {
                Some(super::Camera::Wardrobe { yaw, .. }) => format!(
                    "人物三维预览，视角 {}°",
                    yaw.rem_euclid(360.).round() as i32 % 360
                ),
                _ => "人物三维预览，正在绘制".to_owned(),
            })
            .aria_description("拖拽或使用方向键旋转，Home 复位")
            .tab_stop(true)
            .track_focus(&self.focus)
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, event: &MouseDownEvent, w, cx| {
                    s.focus.focus(w, cx);
                    s.reset = None;
                    s.drag = Some((event.position, s.yaw, s.pitch));
                }),
            )
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                s.reset = None;
                match event.keystroke.key.as_str() {
                    "left" => s.yaw -= 15.,
                    "right" => s.yaw += 15.,
                    "up" => s.pitch = (s.pitch - 10.).max(-65.),
                    "down" => s.pitch = (s.pitch + 10.).min(65.),
                    "home" => s.reset_pose(w, cx),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify()
            }))
            .child(preview);
        let tab = |id: &'static str, label: &'static str, delta: f32| {
            Button::new(id)
                .ghost()
                .accessibility_label(label)
                .icon(if delta < 0. {
                    IconName::ChevronLeft
                } else {
                    IconName::ChevronRight
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.reset = None;
                    s.yaw += delta;
                    cx.notify()
                }))
        };
        let rich = cx
            .try_global::<crate::preferences::Preferences>()
            .is_some_and(|p| p.effects.rich(p.resources));
        let stage = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .p(px(22.))
            .gap_2()
            .bg(if rich {
                linear_gradient(
                    152.,
                    linear_color_stop(cx.theme().accent, 0.),
                    linear_color_stop(cx.theme().background, 1.),
                )
            } else {
                cx.theme().accent.into()
            })
            .child(
                div()
                    .w_full()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(22.))
                    .child(name.to_owned()),
            )
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} · {}",
                        if online {
                            "在线账号"
                        } else {
                            "离线玩家"
                        },
                        if skin.is_some_and(|s| s.slim) {
                            "纤细模型"
                        } else {
                            "经典模型"
                        }
                    )),
            )
            .child(
                div()
                    .w_full()
                    .relative()
                    .when(rich, |s| {
                        s.child(
                            div()
                                .absolute()
                                .bottom(relative(0.16))
                                .left(relative(0.35))
                                .w(relative(0.30))
                                .h(relative(0.055))
                                .rounded_full()
                                .bg(black().opacity(0.14)),
                        )
                    })
                    .child(orbit),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .gap_2()
                    .px_2()
                    .h(px(36.))
                    .bg(cx.theme().secondary)
                    .child(tab("rotate-left", "向左旋转", -45.))
                    .child(format!(
                        "{}°",
                        self.yaw.rem_euclid(360.).round() as i32 % 360
                    ))
                    .child(tab("rotate-right", "向右旋转", 45.))
                    .child(
                        Button::new("reset-pose")
                            .ghost()
                            .label("复位")
                            .on_click(cx.listener(|s, _, w, cx| s.reset_pose(w, cx))),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("拖拽查看 360° · 方向键旋转 · Home 复位"),
            )
            .child(
                Checkbox::new("wear-layers")
                    .label("显示帽子与服装外层")
                    .tooltip("只改变衣柜中的预览，不会修改皮肤文件")
                    .checked(self.layers)
                    .on_click(cx.listener(|s, value, _, cx| {
                        s.layers = *value;
                        cx.notify()
                    })),
            );
        let mut tools = div()
            .w(px(262.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().secondary)
            .child(
                crate::ui::row()
                    .child(
                        Icon::from(assets::IconName::Shirt)
                            .size(px(19.))
                            .text_color(cx.theme().primary),
                    )
                    .child(crate::ui::section("我的衣柜")),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(skin.map_or("尚未取得皮肤", |s| s.label.as_str()).to_owned()),
            );
        if online {
            let littleskin = matches!(&self.target,Some(AppearanceTarget::Account(id)) if id.starts_with("littleskin-"));
            tools = tools
                .child(
                    Button::new("provider-site")
                        .primary()
                        .label(if littleskin {
                            "更换皮肤 · LittleSkin 衣柜"
                        } else {
                            "更换皮肤 · Minecraft 官网"
                        })
                        .on_click(move |_, _, cx| {
                            cx.open_url(if littleskin {
                                "https://littleskin.cn/user/closet"
                            } else {
                                "https://www.minecraft.net/msaprofile/mygames/editskin"
                            })
                        }),
                )
                .child(
                    Button::new("refresh-profile")
                        .outline()
                        .label("刷新账号皮肤")
                        .on_click(cx.listener(|s, _, _, cx| s.read_skin(cx))),
                );
        } else {
            tools = tools
                .child(
                    Button::new("choose-skin")
                        .primary()
                        .label("选择皮肤 PNG…")
                        .tooltip("仅替换当前离线身份的本机皮肤。原始图片保持不变。")
                        .h(px(36.))
                        .disabled(self.saving)
                        .on_click(cx.listener(|s, _, _, cx| s.choose_png(false, cx))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("只对当前离线身份生效，不会上传。其他玩家未必能看到。"),
                )
                .child(
                    Button::new("default-skin")
                        .ghost()
                        .label("恢复离线默认造型")
                        .disabled(self.saving)
                        .on_click(cx.listener(|s, _, _, cx| s.save(None, false, cx))),
                );
        }
        let preview = skin.is_some_and(|s| s.preview);
        tools = tools.child(
            self.options_open
                .button("import-options", "预览与导入选项", window, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.options_open.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if self.options_open.open() {
            tools = tools.child(
                Checkbox::new("preview-only")
                    .label("仅在启动器中覆盖人物预览")
                    .checked(preview)
                    .disabled(self.saving || skin.is_none())
                    .on_click(cx.listener(|s, v, _, cx| s.set_preview(*v, cx))),
            );
            if preview || !online {
                tools = tools.child(
                    Checkbox::new("slim-import")
                        .label("按纤细模型导入")
                        .checked(self.model_slim)
                        .disabled(self.saving)
                        .on_click(cx.listener(|s, value, _, cx| {
                            s.model_slim = *value;
                            cx.notify()
                        })),
                );
            }
            if preview {
                tools = tools.child(
                    Button::new("preview-png")
                        .outline()
                        .label("选择预览 PNG")
                        .disabled(self.saving)
                        .on_click(cx.listener(|s, _, _, cx| s.choose_png(true, cx))),
                );
            }
        }
        tools = tools.child(
            self.history_open
                .button("history", "皮肤历史", window, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.history_open.toggle(cx.reduce_motion());
                    if s.history_open.open() {
                        s.load_history(None, cx)
                    }
                    cx.notify()
                })),
        );
        if self.history_open.open() {
            tools = tools
                .child(
                    Checkbox::new("retain-history")
                        .label("保留已同步的历史皮肤")
                        .checked(self.history_value.unwrap_or(false))
                        .disabled(self.history_value.is_none())
                        .on_click(cx.listener(|s, v, _, cx| s.load_history(Some(*v), cx))),
                )
                .child(
                    Button::new("reveal-history")
                        .outline()
                        .label("打开历史皮肤文件夹")
                        .on_click(cx.listener(|s, _, _, cx| {
                            let svc = s.service.clone();
                            let task = s
                                .runtime
                                .spawn_blocking(move || svc.skin_history_directory());
                            cx.spawn(async move |view, cx| {
                                let r = task
                                    .await
                                    .map_err(|e| e.to_string())
                                    .and_then(|r| r.map_err(|e| e.message));
                                let _ = view.update(cx, |s, cx| match r {
                                    Ok(path) => cx.open_with_system(&path),
                                    Err(e) => {
                                        s.notice = Some(e);
                                        cx.notify()
                                    }
                                });
                            })
                            .detach();
                        })),
                );
        }
        if let Some(text) = &self.notice {
            tools = tools.child(
                div()
                    .id("skin-feedback")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .text_sm()
                    .child(text.clone()),
            )
        }
        div()
            .w_full()
            .flex()
            .items_stretch()
            .child(stage)
            .child(tools)
    }
}
