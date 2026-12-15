use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Mode {
    Vanilla,
    Paper,
    Packs,
}

impl Mode {
    fn slot(self) -> usize {
        usize::from(self == Self::Paper)
    }

    fn core(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Paper => "Paper",
            Self::Packs => unreachable!("community selection uses a pack"),
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Self::Vanilla => "选择 Minecraft 版本",
            Self::Paper => "选择 Paper 版本",
            Self::Packs => "搜索整合包",
        }
    }
}

pub(super) struct Form {
    pub(super) mode: Mode,
    pub(super) accepted: bool,
    intent: String,
    channel: Channel,
    paper: Option<HashSet<String>>,
    issue: Option<String>,
    version: [Option<String>; 2],
    channel_picker: Picker,
    version_picker: Picker,
}

impl Form {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Intake>) -> (Self, Vec<Subscription>) {
        let channel_picker = picker::new(w, cx);
        let version_picker = picker::new(w, cx);
        let channel = cx.subscribe(&channel_picker, |s: &mut Intake, _, event: &Confirm, cx| {
            if s.create.mode != Mode::Vanilla {
                return;
            }
            s.create.channel = if event.0 == "snapshot" {
                Channel::Snapshot
            } else {
                Channel::Release
            };
            s.reset_terms();
            let window = s.window;
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |s, cx| s.sync_managed(w, cx));
                });
            });
        });
        let version = cx.subscribe(&version_picker, |s: &mut Intake, _, event: &Confirm, cx| {
            if s.create.mode != Mode::Packs {
                s.create.version[s.create.mode.slot()] = Some(event.0.clone());
                s.reset_terms();
                cx.notify();
            }
        });
        (
            Self {
                mode: Mode::Vanilla,
                accepted: false,
                intent: uuid::Uuid::new_v4().simple().to_string(),
                channel: Channel::Release,
                paper: None,
                issue: None,
                version: [None, None],
                channel_picker,
                version_picker,
            },
            vec![channel, version],
        )
    }

    pub(super) fn close(&self, cx: &mut App) {
        for p in [&self.version_picker, &self.channel_picker] {
            p.update(cx, |p, cx| p.close(cx));
        }
    }
}

impl Intake {
    pub(super) fn reset_terms(&mut self) {
        self.create.accepted = false;
        self.create.intent = uuid::Uuid::new_v4().simple().to_string();
    }

    pub(super) fn load_creation(&mut self, cx: &mut Context<Self>) {
        if self.create.mode == Mode::Packs {
            self.enter_packs(cx);
            return;
        }
        if self.games.is_some() && (self.create.mode != Mode::Paper || self.create.paper.is_some())
        {
            let window = self.window;
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |s, cx| s.sync_managed(w, cx));
                });
            });
            return;
        }
        self.create.issue = None;
        let service = self.service.clone();
        let data = self.data.clone();
        let needs_games = self.games.is_none();
        let needs_paper = self.create.mode == Mode::Paper && self.create.paper.is_none();
        let fetch = async move {
            let game = async {
                if needs_games {
                    official_versions(&service).await.map(Some)
                } else {
                    Ok(None)
                }
            };
            let paper = async {
                if !needs_paper {
                    return Ok(None);
                }
                tokio::task::spawn_blocking(move || {
                    decode::<HashSet<String>>(
                        request(&data, json!({"op":"paperVersions"}))?,
                        "paperVersions",
                    )
                    .map(Some)
                })
                .await
                .map_err(|e| e.to_string())?
            };
            tokio::join!(game, paper)
        };
        self.load(
            async move { Ok(fetch.await) },
            |s, response, w, cx| {
                match response {
                    Ok((game, paper)) => {
                        if let Ok(Some(games)) = &game {
                            s.games = Some(games.clone());
                        }
                        if let Ok(Some(paper)) = &paper {
                            s.create.paper = Some(paper.clone());
                        }
                        s.create.issue = game.err().or_else(|| paper.err());
                        s.sync_managed(w, cx);
                    }
                    Err(e) => s.create.issue = Some(e),
                }
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    fn sync_managed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Some(Page::Create) || self.create.mode == Mode::Packs {
            return;
        }
        let mode = self.create.mode;
        let snapshot = self.games.as_deref().unwrap_or_default();
        let by_channel = |channel: Channel| snapshot.iter().any(|v| v.channel == channel);
        if mode == Mode::Vanilla
            && !by_channel(self.create.channel)
            && by_channel(Channel::Snapshot)
        {
            self.create.channel = Channel::Snapshot;
        }
        let mut channels = Vec::new();
        if by_channel(Channel::Release) {
            channels.push(Choice::new("release", "正式版", ""));
        }
        if by_channel(Channel::Snapshot) {
            channels.push(Choice::new("snapshot", "快照 / 测试版", ""));
        }
        picker::sync(
            &self.create.channel_picker,
            channels,
            Some(&self.create.channel.as_str().into()),
            w,
            cx,
        );
        let rows = version_choices(snapshot.iter().filter(|v| {
            if mode == Mode::Paper {
                v.channel == Channel::Release
                    && self
                        .create
                        .paper
                        .as_ref()
                        .is_some_and(|paper| paper.contains(&v.id))
            } else {
                v.channel == self.create.channel
            }
        }));
        let value = &mut self.create.version[mode.slot()];
        if value
            .as_ref()
            .is_none_or(|v| !rows.iter().any(|row| row.value == *v))
        {
            *value = rows.first().map(|r| r.value.clone());
        }
        picker::sync(&self.create.version_picker, rows, value.as_ref(), w, cx);
        cx.notify();
    }

    fn choose_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if mode == self.create.mode {
            return;
        }
        self.stop_read();
        self.packs.suspend(cx);
        self.clear_extension_art(cx);
        self.create.close(cx);
        self.create.mode = mode;
        self.issue = None;
        self.reset_terms();
        self.load_creation(cx);
        cx.notify();
    }

    pub(super) fn creation_view(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let tabs = crate::ui::row().gap_3().w_full().flex_shrink_0().children(
            [
                (
                    Mode::Vanilla,
                    "vanilla-mode",
                    "原版",
                    "经典生存与创造",
                    "从 Minecraft 官方版本目录选择正式版或快照。",
                    0,
                ),
                (
                    Mode::Paper,
                    "paper-mode",
                    "Paper",
                    "适合插件服",
                    "只列出能取得 Paper 构建的正式版。",
                    2,
                ),
                (
                    Mode::Packs,
                    "pack-mode",
                    "社区整合包",
                    "从玩法出发",
                    "浏览 Modrinth 和 CurseForge 上有服务端文件的整合包。",
                    5,
                ),
            ]
            .into_iter()
            .map(|(mode, id, title, summary, help, art)| {
                let active = self.create.mode == mode;
                Button::new(id)
                    .ghost()
                    .accessibility_label(title)
                    .tooltip(help)
                    .p_0()
                    .h(px(82.))
                    .flex_1()
                    .min_w_0()
                    .toggled(active)
                    .rounded(px(14.))
                    .child(
                        crate::ui::row()
                            .size_full()
                            .gap_2()
                            .px(px(15.))
                            .rounded(px(14.))
                            .border_1()
                            .border_color(if active {
                                t.primary
                            } else {
                                t.border.opacity(0.6)
                            })
                            .bg(if active {
                                t.primary.opacity(0.11)
                            } else {
                                t.secondary
                            })
                            .hover(|d| d.bg(t.button_hover))
                            .child(
                                crate::ui::column()
                                    .flex_1()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(hint(summary, cx).truncate()),
                            )
                            .child(
                                img(crate::art::island(art))
                                    .size(px(61.))
                                    .object_fit(ObjectFit::Contain)
                                    .flex_shrink_0(),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.choose_mode(mode, cx)))
            }),
        );
        let mode = self.create.mode;
        let body = if mode == Mode::Packs {
            self.packs_view(cx)
        } else {
            let version = self.create.version[mode.slot()].as_ref();
            let available = !self.waiting && self.create.issue.is_none() && version.is_some();
            let channels = mode == Mode::Vanilla
                && self.games.as_ref().is_some_and(|v| {
                    v.iter().any(|e| e.channel == Channel::Release)
                        && v.iter().any(|e| e.channel == Channel::Snapshot)
                });
            let options=panel(cx).flex_1().w_auto().gap_3()
                .child(crate::ui::row().child(subtitle(mode.heading()))
                  .child(crate::ui::explain("build-selection","版本选择","新建服务器会在本机单独创建目录，现有服务器保持原样。","选择版本后，客户端也需要能与它配合。使用插件时还要核对核心类型和插件支持的版本。",cx)))
                .when(self.waiting, |d| d.child(hint("正在读取可用版本…", cx)))
                .when(!self.waiting && !available, |d| {
                    d.children(
                        self.create
                            .issue
                            .as_ref()
                            .map(|e| error("build-versions-error", e, cx)),
                    )
                    .when(self.create.issue.is_none(), |d| {
                        d.child(hint("来源没有返回可选版本。", cx))
                    })
                    .child(
                        div().child(
                            Button::new("reload-build-versions")
                                .outline()
                                .label("重新加载")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.issue = None;
                                    s.load_creation(cx);
                                })),
                        ),
                    )
                })
                .when(available, |d| {
                    d.when(channels, |d| {
                        d.child(
                            version_field(
                                &self.create.channel_picker,
                                "发行类型",
                                "选择发行类型",
                                "",
                                cx,
                            )
.max_w(px(315.)),
                        )
                    })
                    .child(
                        version_field(
                            &self.create.version_picker,
                            "Minecraft 版本",
                            "选择 Minecraft 版本",
                            "搜索 Minecraft 版本",
                            cx,
                        )
                        .max_w(px(770.)),
                    )
                    .children(
                        version
                            .and_then(|id| self.games.as_ref()?.iter().find(|v| &v.id == id))
                            .map(|v| hint(version_fact(v), cx)),
                    )
                });
            let receipt = crate::ui::panel(cx)
                .w(relative(0.43))
                .gap_3()
                .child(subtitle("本次创建"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.primary)
                        .child(if available {
                            format!(
                                "{} · Minecraft {}",
                                if mode == Mode::Vanilla {
                                    "原版"
                                } else {
                                    "Paper"
                                },
                                version.map(String::as_str).unwrap_or("")
                            )
                        } else if self.waiting {
                            "正在确认版本…".into()
                        } else {
                            "尚未选定版本".into()
                        }),
                )
                .child(self.terms(available, cx));
            crate::ui::row()
                .items_start()
                .gap_4()
                .child(options)
                .child(receipt)
        };
        div()
            .when(self.browsing_packs(), |d| d.flex_1().min_h_0())
            .flex()
            .flex_col()
            .gap_4()
            .child(tabs)
            .child(body)
    }

    pub(super) fn terms(&self, ready: bool, cx: &mut Context<Self>) -> Div {
        crate::ui::column()
            .gap_3()
            .child(hint(
                "创建到本机新目录。完成后由你开服，任务可在下载中心查看。",
                cx,
            ))
            .child(
                crate::ui::row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Checkbox::new("server-eula")
                            .label("我同意 Minecraft EULA")
                            .checked(self.create.accepted)
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, checked: &bool, _, cx| {
                                s.create.accepted = *checked;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("read-server-eula")
                            .ghost()
                            .label("阅读条款")
                            .p_0()
                            .accessibility_label("阅读 Minecraft EULA")
                            .icon(crate::ui::icon(Glyph::ArrowUpRight))
                            .tooltip("在浏览器中阅读 Minecraft 最终用户许可协议")
                            .on_click(|_, _, cx| cx.open_url("https://www.minecraft.net/eula")),
                    ),
            )
            .child(
                crate::ui::row()
                    .flex_wrap()
                    .pt_1()
                    .child(
                        Button::new("create-server-submit")
                            .primary()
                            .h(px(40.))
                            .icon(crate::ui::icon(Glyph::Download))
                            .label(if self.writing {
                                "正在提交…"
                            } else {
                                "下载并创建"
                            })
                            .disabled(!ready || !self.create.accepted || self.writing)
                            .on_click(cx.listener(|s, _, _, cx| s.submit(cx))),
                    )
                    .child(
                        Button::new("create-check-tasks")
                            .ghost()
                            .h(px(40.))
                            .label("查看建服任务")
                            .tooltip("查看进度、暂停下载或请求停止。")
                            .on_click(cx.listener(|s, _, _, cx| s.go(Tab::Tasks, cx))),
                    ),
            )
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.create.accepted {
            return;
        }
        let mut input = if self.create.mode == Mode::Packs {
            let Some(input) = self.pack_recipe() else {
                return;
            };
            input
        } else {
            let Some(version) = &self.create.version[self.create.mode.slot()] else {
                return;
            };
            json!({"kind":self.create.mode.core(),"version":version})
        };
        input["acceptEula"] = json!(true);
        input["requestId"] = json!(self.create.intent);
        self.write_creation(json!({"op":"creationStart","input":input}), true, cx);
    }
}

pub(super) fn version_field(
    picker: &Picker,
    label: &'static str,
    placeholder: &'static str,
    search: &'static str,
    cx: &App,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(hint(label, cx))
        .child(
            div().w_full().h(px(38.)).child(
                Field::new(picker)
                    .accessibility_label(label)
                    .placeholder(placeholder)
                    .search_placeholder(search)
                    .menu_width(px(350.)),
            ),
        )
}
