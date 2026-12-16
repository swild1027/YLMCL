//! Inline preview and explicit merge; playback and the home image remain
//! owned by the player workspace, not by this settings section.
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

use super::{muted, section, title};
use crate::{
    file_work::FileWork,
    home_scene::{self, HomeScene},
    legacy_media::{self, Bundle, Entry},
    music::{self, Music},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    *,
};
use std::{path::PathBuf, sync::Arc};

struct Preview {
    source: PathBuf,
    bundle: Arc<Bundle>,
    scene: bool,
    playback: bool,
}

pub(super) struct Panel {
    data: PathBuf,
    files: FileWork,
    home: Entity<HomeScene>,
    music: Entity<Music>,
    preview: Option<Preview>,
    work: Option<&'static str>,
    feedback: Vec<Result<String, String>>,
}

impl Panel {
    pub(super) fn new(
        data: PathBuf,
        files: FileWork,
        home: Entity<HomeScene>,
        music: Entity<Music>,
    ) -> Self {
        Self {
            data,
            files,
            home,
            music,
            preview: None,
            work: None,
            feedback: Vec::new(),
        }
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.work = Some("正在选择导出位置");
        self.feedback.clear();
        let picker = cx.prompt_for_new_path(&self.data, Some("ylmcl.ylmcl-media"));
        let data = self.data.clone();
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let result = match picker
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            {
                Ok(Some(path)) => {
                    let _ = view.update(cx, |s, cx| {
                        s.work = Some("正在导出媒体");
                        cx.notify();
                    });
                    files
                        .run(move || legacy_media::export(&data, &path))
                        .await
                        .and_then(|r| r)
                        .map(|()| Some("媒体已导出。"))
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                s.feedback = result
                    .transpose()
                    .into_iter()
                    .map(|v| v.map(String::from))
                    .collect();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn receive(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.work.is_some() || self.preview.is_some() {
            return false;
        }
        self.choose_from(Some(path), cx);
        true
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        self.choose_from(None, cx)
    }
    fn choose_from(&mut self, supplied: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.work = Some("正在选择媒体迁移包…");
        self.feedback.clear();
        let picker = crate::intake::select(
            cx,
            supplied,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择导出的 .ylmcl-media 文件".into()),
            },
        );
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let result = match picker.await {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = view.update(cx, |s, cx| {
                            s.work = Some("正在读取媒体清单…");
                            cx.notify();
                        });
                        files
                            .run(move || {
                                let (_, bundle) = legacy_media::open(&path)?;
                                Ok::<_, String>(Preview {
                                    source: path,
                                    bundle: Arc::new(bundle),
                                    scene: false,
                                    playback: false,
                                })
                            })
                            .await
                            .and_then(|r| r)
                            .map(Some)
                    } else {
                        Ok(None)
                    }
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                match result {
                    Ok(Some(preview)) => s.preview = Some(preview),
                    Ok(None) => (),
                    Err(e) => s.feedback.push(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        let Some(Preview {
            source,
            bundle,
            scene,
            playback,
        }) = &self.preview
        else {
            return;
        };
        if !self.home.read(cx).can_migrate() || !self.music.read(cx).can_migrate() {
            self.feedback = vec![Err("图片库或音乐库正在更新，请稍后再迁入。".into())];
            cx.notify();
            return;
        }
        let (source, bundle, scene, playback) = (source.clone(), bundle.clone(), *scene, *playback);
        self.feedback.clear();
        self.work = Some("正在验证素材并写入本机副本…");
        let data = self.data.clone();
        let home = self.home.clone();
        let music = self.music.clone();
        home.update(cx, |s, cx| s.begin_migration(cx));
        music.update(cx, |s, cx| s.begin_migration(cx));
        let task = self.files.run(move || {
            let (mut file, latest) = legacy_media::open(&source)?;
            if latest != *bundle {
                return Err("媒体迁移包已改变，请重新选择并预览。".into());
            }
            Ok::<_, String>((
                HomeScene::migrate(&data, &mut file, &latest, scene),
                Music::migrate(&data, &mut file, &latest, playback),
            ))
        });
        cx.spawn(async move |view, cx| {
            let mut feedback = Vec::new();
            let (image, sound) = match task.await.and_then(|r| r) {
                Ok((image, sound)) => (
                    settle(image, "图片", home_scene::Imported::count, &mut feedback),
                    settle(sound, "音乐", music::Imported::count, &mut feedback),
                ),
                Err(e) => {
                    feedback.push(Err(e));
                    (None, None)
                }
            };
            if scene && let Some(image) = &image {
                feedback.push(if image.applied_scene() {
                    Ok("首页取景与轮换已应用。".into())
                } else {
                    Err("未应用首页取景：同编号的本机副本不可用，请在图库中重新关联。".into())
                });
            }
            if playback && sound.is_some() {
                feedback.push(Ok("音乐偏好已应用。".into()));
            }
            home.update(cx, |s, cx| s.finish_migration(image, cx));
            music.update(cx, |s, cx| s.finish_migration(sound, cx));
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                if feedback.iter().all(Result::is_ok) {
                    s.preview = None;
                }
                s.feedback = feedback;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn settle<T>(
    result: Result<T, String>,
    label: &str,
    count: impl FnOnce(&T) -> usize,
    feedback: &mut Vec<Result<String, String>>,
) -> Option<T> {
    match result {
        Ok(value) => {
            let n = count(&value);
            feedback.push(Ok(if n == 0 {
                format!("{label}：没有需要新增的副本。")
            } else {
                format!("{label}：已加入 {n} 项。")
            }));
            Some(value)
        }
        Err(e) => {
            feedback.push(Err(format!("{label}未迁入：{e}")));
            None
        }
    }
}

fn preview_count(entries: &[Entry], label: &str) -> String {
    let full = entries.iter().filter(|entry| entry.available()).count();
    let missing = entries.len() - full;
    if missing == 0 {
        format!("{label} {full} 项")
    } else {
        format!("{label} {full} 项，另有 {missing} 项未随包导出")
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.work.is_some();
        section(cx)
            .child(title("图片与音乐迁移"))
            .child(muted("先迁入媒体，再导入设置以恢复图片引用。相同编号的素材会跳过。兼容旧版迁移包。", cx))
            .child(
                div().flex().items_center().gap_3().flex_wrap()
                    .child(Button::new("media-export").outline().label("导出媒体包…").disabled(busy).on_click(cx.listener(|s,_,_,cx|s.export(cx))))
                    .child(Button::new("media-migration-choose").outline()
                        .label(if self.preview.is_some() { "改选迁移包…" } else { "打开迁移包…" })
                        .disabled(busy).on_click(cx.listener(|s, _, _, cx| s.choose(cx))))
                    .children(self.work.map(|progress| muted(progress, cx).id("media-migration-progress").role(Role::Status)))
            )
            .children(self.preview.as_ref().map(|preview| {
                let plan = &preview.bundle;
                let use_scene = plan.can_apply_scene();
                let assets = plan.pictures.iter().chain(&plan.tracks).any(Entry::available);
                let name = preview.source.file_name().unwrap_or(preview.source.as_os_str()).to_string_lossy().into_owned();
                div().flex().flex_col().gap_3().border_t_1()
                    .border_color(cx.theme().border).pt_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(muted(preview_count(&plan.pictures, "首页图片"), cx))
                    .child(muted(preview_count(&plan.tracks, "背景音乐"), cx))
                    .children(plan.scene.preset().map(|preset| muted(format!("包中选中的内置场景：{}", preset.name()), cx)))
                    .children(plan.pictures.iter().chain(&plan.tracks).any(|entry| !entry.available())
                        .then(|| muted("缺失素材可在原设备重新关联后再导出。", cx)))
                    .children((!use_scene).then(|| muted(
                        if plan.scene.unavailable_preset {
                            "这份包没有标明旧版当前画面。若选择的是蓝夜营地，可用更新后的旧版重新导出；其他素材仍可入库。"
                        } else {
                            "选中的首页图不在迁移包内。本次可入库其他素材，但不会替换本机首页画面。"
                        }, cx)))
                    .child(Checkbox::new("media-migration-scene").label("同时应用包中首页取景与轮换")
                        .checked(preview.scene).disabled(busy || !use_scene)
                        .on_click(cx.listener(|s, checked, _, cx| {
                            if let Some(p) = &mut s.preview { p.scene = *checked; cx.notify(); }
                        })))
                    .child(Checkbox::new("media-migration-options").label("同时应用包中音乐偏好（不会立即开始播放）")
                        .checked(preview.playback).disabled(busy)
                        .on_click(cx.listener(|s, checked, _, cx| {
                            if let Some(p) = &mut s.preview { p.playback = *checked; cx.notify(); }
                        })))
                    .child(div().flex().flex_wrap().gap_2()
                        .child(Button::new("media-migration-apply").primary().label("迁入本机")
                            .disabled(busy || !(assets || preview.scene || preview.playback))
                            .on_click(cx.listener(|s, _, _, cx| s.apply(cx))))
                        .child(Button::new("media-migration-cancel").ghost().label("取消")
                            .disabled(busy).on_click(cx.listener(|s, _, _, cx| {
                                s.preview = None;
                                s.feedback.clear();
                                cx.notify();
                            }))))
            }))
            .children(self.feedback.iter().enumerate().map(|(i, result)| match result {
                Ok(msg) => muted(msg.clone(), cx).id(("media-migration-result", i)).role(Role::Status),
                Err(e) => div().id(("media-migration-result", i)).role(Role::Alert).text_sm().text_color(cx.theme().danger).child(e.clone()),
            }))
    }
}
