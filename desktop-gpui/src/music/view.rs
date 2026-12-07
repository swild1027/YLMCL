use super::*;
use crate::{
    picker::{self, Choice, Confirm, Field, Picker},
    settings::muted,
};
use gpui_kit::component::{
    ActiveTheme, Disableable, WindowExt,
    button::{Button, ButtonVariant, ButtonVariants},
    checkbox::Checkbox,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};

pub(super) struct Controls {
    window: AnyWindowHandle,
    picker: Picker,
    rail: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl Music {
    fn bind_controls(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .controls
            .as_ref()
            .is_none_or(|v| v.window != w.window_handle())
        {
            let picker = picker::new(w, cx);
            let rail = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(f32::from(self.volume))
            });
            let selected = cx.subscribe(&picker, |s, _, Confirm(id), cx| {
                s.target = Some(id.clone());
                cx.notify();
            });
            let volume = cx.subscribe(&rail, |s, _, event, cx| {
                if s.working {
                    return;
                }
                match event {
                    SliderEvent::Change(SliderValue::Single(value)) => {
                        s.volume = value.round().clamp(0., 100.) as u8;
                        s.send(audio::Command::Volume(s.volume));
                        cx.notify();
                    }
                    SliderEvent::Release(SliderValue::Single(value)) => {
                        let volume = value.round().clamp(0., 100.) as u8;
                        let mut options = s.options();
                        if options.volume != volume {
                            options.volume = volume;
                            s.change(Change::Options(options), cx);
                        }
                    }
                    _ => (),
                }
            });
            self.controls = Some(Controls {
                window: w.window_handle(),
                picker,
                rail,
                _subscriptions: vec![selected, volume],
            });
        }
        let controls = self.controls.as_ref().unwrap();
        let value = SliderValue::Single(f32::from(self.volume));
        if controls.rail.read(cx).value() != value {
            controls.rail.update(cx, |s, cx| s.set_value(value, w, cx));
        }
    }

    fn remove(&self, track: Track, w: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let owner = cx.weak_entity();
        w.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let id = track.id.clone();
            d.confirm()
                .centered()
                .title(format!("从音乐库移除「{}」？", track.name))
                .description("只移除启动器保存的副本，不删除你选择过的原始文件。")
                .ok_text("移除副本")
                .cancel_text("取消")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| s.change(Change::Remove(id.clone()), cx));
                    true
                })
        });
    }

    fn status(&self) -> String {
        if self.config.is_none() {
            return if self.working {
                "正在读取音乐库…"
            } else {
                "音乐库未载入"
            }
            .into();
        }
        let Some(track) = self.active_track() else {
            return "未添加音乐".into();
        };
        if self.wanted && self.options().pause_in_game {
            match self.gate {
                Gate::Checking => return "正在核对游戏状态…".into(),
                Gate::Running => return format!("游戏运行中 · 退出后播放「{}」", track.name),
                Gate::Unknown => return "游戏状态未确认 · 暂不恢复音乐".into(),
                Gate::Clear => (),
            }
        }
        match self.output {
            Output::Playing if self.wanted => format!("正在播放 · {}", track.name),
            Output::Preparing => format!("正在启动播放 · {}", track.name),
            _ => format!("未播放 · {}", track.name),
        }
    }
}

impl Render for Music {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bind_controls(w, cx);
        let loaded = self.config.is_some();
        let tracks = self
            .config
            .as_ref()
            .map(|c| c.tracks.as_slice())
            .unwrap_or(&[]);
        let options = self.options();
        let busy = self.working;
        let have_tracks = !tracks.is_empty();
        let target = self
            .target
            .as_ref()
            .and_then(|id| tracks.iter().find(|t| &t.id == id))
            .cloned();
        let rail = self.controls.as_ref().unwrap().rail.clone();
        let picker = self.controls.as_ref().unwrap().picker.clone();
        picker::sync(
            &picker,
            tracks
                .iter()
                .map(|t| Choice::new(&t.id, &t.name, ""))
                .collect(),
            target.as_ref().map(|t| &t.id),
            w,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("背景音乐"),
            )
            .child(
                muted(self.status(), cx)
                    .id("music-status")
                    .role(Role::Status),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("music-import")
                            .outline()
                            .label("添加本地音乐…")
                            .disabled(busy || !loaded)
                            .on_click(cx.listener(|s, _, _, cx| s.choose(Choose::Import, cx))),
                    )
                    .children(have_tracks.then(|| {
                        Button::new("music-play-pause")
                            .outline()
                            .label(if self.wanted { "暂停" } else { "播放" })
                            .on_click(cx.listener(|s, _, _, cx| s.request_play(!s.wanted, cx)))
                    }))
                    .children(have_tracks.then(|| {
                        Button::new("music-next")
                            .ghost()
                            .label("下一首")
                            .on_click(cx.listener(|s, _, _, cx| s.next(true, cx)))
                    }))
                    .children(
                        (!loaded || self.notice.as_ref().is_some_and(Result::is_err)).then(|| {
                            Button::new("music-reload")
                                .ghost()
                                .label("重新读取")
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| s.load(cx)))
                        }),
                    ),
            )
            .children(have_tracks.then(|| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(rems(20.)).max_w_full().h_9().child(
                            Field::new(&picker)
                                .accessibility_label("选择音乐条目")
                                .placeholder("选择音乐以播放或管理…")
                                .search_placeholder("查找音乐")
                                .disabled(busy),
                        ),
                    )
                    .children(target.map(|track| {
                        let play = track.id.clone();
                        let replace = track.clone();
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("music-play-selected")
                                    .outline()
                                    .label("播放这首")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.selected = Some(play.clone());
                                        s.request_play(true, cx);
                                    })),
                            )
                            .child(
                                Button::new("music-relink")
                                    .ghost()
                                    .label("重新关联…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.choose(Choose::Replace(replace.clone()), cx)
                                    })),
                            )
                            .child(
                                Button::new("music-remove")
                                    .ghost()
                                    .label("移除副本…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.remove(track.clone(), w, cx)
                                    })),
                            )
                    }))
            }))
            .child(
                div()
                    .max_w(rems(30.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(muted("音量", cx))
                    .child(
                        div().flex_1().min_w_0().child(
                            Slider::new(&rail)
                                .accessibility_label("背景音乐音量")
                                .disabled(busy || !loaded),
                        ),
                    )
                    .child(muted(format!("{}%", self.volume), cx).w_12()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        Checkbox::new("music-shuffle")
                            .label("随机播放")
                            .checked(options.shuffle)
                            .disabled(busy || !loaded)
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.change(
                                    Change::Options(Options {
                                        shuffle: *v,
                                        ..s.options()
                                    }),
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Checkbox::new("music-autoplay")
                            .label("打开启动器时播放")
                            .checked(options.autoplay)
                            .disabled(busy || !loaded)
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.change(
                                    Change::Options(Options {
                                        autoplay: *v,
                                        ..s.options()
                                    }),
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Checkbox::new("music-pause-in-game")
                            .label("游戏运行时暂停，退出后继续")
                            .checked(options.pause_in_game)
                            .disabled(busy || !loaded)
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.change(
                                    Change::Options(Options {
                                        pause_in_game: *v,
                                        ..s.options()
                                    }),
                                    cx,
                                );
                            })),
                    ),
            )
            .children(self.notice.as_ref().map(|notice| {
                match notice {
                    Ok(message) => muted(message.clone(), cx)
                        .id("music-notice")
                        .role(Role::Status),
                    Err(message) => div()
                        .id("music-error")
                        .role(Role::Alert)
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message.clone()),
                }
            }))
    }
}
