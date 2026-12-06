use super::super::{Desktop, Event, Page};
use crate::player::{Row, subtitle};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::sync::Arc;
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{ListLocalModsRequest, ListLocalModsResponse, SetLocalModEnabledRequest};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Overview,
    Settings,
    Mods,
    Archive,
}
pub(crate) struct Manage {
    row: Row,
    service: Arc<AppService>,
    runtime: Handle,
    tab: Section,
    archive: Option<Entity<super::archive::Panel>>,
    archives: Entity<super::archive::Archives>,
    launch: Option<Entity<crate::settings::Editor>>,
    launch_saved: Option<Subscription>,
    policy: Option<Entity<crate::java::policy::Policy>>,
    login: Option<Entity<crate::accounts::policy::Policy>>,
    busy: bool,
    list: Option<ListLocalModsResponse>,
    error: Option<String>,
    owner: WeakEntity<Desktop>,
    landscape: Arc<Image>,
}
impl Desktop {
    pub(crate) fn manage(&mut self, id: &str, mods: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .shelf
            .as_ref()
            .and_then(|s| s.rows.iter().find(|r| r.instance.id == id))
            .cloned()
        else {
            return;
        };
        let archives = self.archives.clone();
        let owner = cx.weak_entity();
        let landscape = self.landscape.clone();
        let service = self.service.clone();
        let runtime = self.runtime.clone();
        self.before_page(Page::Manage, cx);
        self.return_focus = w.focused(cx);
        self.manage_scroll = self.scroll.offset();
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.manage_from = self.page;
        self.leave_java(cx);
        self.manager = Some(cx.new(|cx| {
            let mut m = Manage {
                row,
                service,
                runtime,
                tab: if mods {
                    Section::Mods
                } else {
                    Section::Overview
                },
                launch: None,
                launch_saved: None,
                archive: None,
                archives,
                policy: None,
                login: None,
                busy: false,
                list: None,
                error: None,
                owner,
                landscape,
            };
            if mods {
                m.read_mods(None, cx)
            }
            m
        }));
        self.page = Page::Manage;
        cx.notify()
    }
    pub(crate) fn open_instance_settings(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage(id, false, w, cx);
        if self.page == Page::Manage
            && let Some(m) = &self.manager
        {
            m.update(cx, |s, cx| s.show_settings(w, cx));
        }
    }
    pub(crate) fn open_note(
        &self,
        id: String,
        previous: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let svc = self.service.clone();
        let rt = self.runtime.clone();
        let send = self.send.clone();
        let owner = cx.weak_entity();
        let restore = w.focused(cx);
        let field = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(4)
                .default_value(previous.clone().unwrap_or_default())
        });
        let input = field.clone();
        let form = cx.new(|_| Note {
            field,
            previous,
            id,
            service: svc,
            runtime: rt,
            busy: false,
            error: None,
            window: w.window_handle(),
            owner,
            send,
        });
        w.open_dialog(cx, move |d, _, cx| {
            let can = !form.read(cx).busy;
            let restore = restore.clone();
            d.centered()
                .title("游戏便签")
                .w(px(460.))
                .overlay_closable(can)
                .keyboard(can)
                .close_button(can)
                .child(form.clone())
                .on_close(move |_, w, cx| {
                    if let Some(f) = restore.clone() {
                        w.defer(cx, move |w, cx| f.focus(w, cx))
                    }
                })
        });
        w.defer(cx, move |w, cx| {
            input.read(cx).focus_handle(cx).focus(w, cx)
        });
    }
}
struct Note {
    field: Entity<TextareaState>,
    previous: Option<String>,
    id: String,
    service: Arc<AppService>,
    runtime: Handle,
    busy: bool,
    error: Option<String>,
    window: AnyWindowHandle,
    owner: WeakEntity<Desktop>,
    send: tokio::sync::mpsc::UnboundedSender<Event>,
}
impl Note {
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.field.read(cx).value().trim().to_owned();
        if text.encode_utf16().count() > 1024 {
            self.error = Some("便签不能超过 1024 个字符。".into());
            cx.notify();
            return;
        }
        let next = (!text.is_empty()).then_some(text);
        let svc = self.service.clone();
        let previous = self.previous.clone();
        let id = self.id.clone();
        let w = self.window;
        let owner = self.owner.clone();
        let send = self.send.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            svc.set_play_note(&id, previous, next)
                .map(|r| (id, r.settings.play_note))
        });
        cx.spawn(async move |v, cx| {
            match task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message))
            {
                Ok((id, note)) => {
                    let _ = w.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |s, cx| {
                            if let Some(m) = &s.manager {
                                m.update(cx, |m, cx| {
                                    if m.row.instance.id == id {
                                        m.row.instance.play_note = note.clone();
                                        cx.notify()
                                    }
                                })
                            }
                            if let Some(row) = s
                                .shelf
                                .as_mut()
                                .and_then(|s| s.rows.iter_mut().find(|r| r.instance.id == id))
                            {
                                row.instance.play_note = note
                            }
                            cx.notify()
                        });
                    });
                    let _ = send.send(Event::RefreshShelf);
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.error = Some(e);
                        s.busy = false;
                        cx.notify()
                    });
                }
            }
        })
        .detach()
    }
}
impl Render for Note {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Textarea::new(&self.field)
                    .aria_label("游戏便签")
                    .disabled(self.busy),
            )
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_color(cx.theme().danger).child(e)),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("note-save")
                        .primary()
                        .label("保存")
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                ),
            )
    }
}
impl Manage {
    pub(crate) fn accounts_changed(
        &mut self,
        list: Result<Vec<ylmcl_contract::AccountSummary>, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(p) = &self.login {
            p.update(cx, |p, cx| p.accounts_changed(list, cx));
        }
    }
    pub(crate) fn rebind(&mut self, w: &Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.launch {
            editor.update(cx, |s, _| s.rebind());
        }
        if let Some(p) = &self.login {
            p.update(cx, |p, _| p.rebind(w));
        }
        if let Some(p) = &self.policy {
            p.update(cx, |p, _| p.rebind(w))
        }
    }
    fn show_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.launch.is_none() {
            let editor = cx.new(|cx| {
                crate::settings::Editor::for_instance(
                    self.row.instance.id.clone(),
                    self.service.clone(),
                    self.runtime.clone(),
                    cx,
                )
            });
            self.launch_saved = Some(cx.subscribe(
                &editor,
                |s, _, _: &crate::settings::LaunchOptionsSaved, cx| {
                    if let Some(owner) = s.owner.upgrade() {
                        let _ = owner.read(cx).send.send(Event::RefreshShelf);
                    }
                },
            ));
            self.launch = Some(editor);
        }
        if self.policy.is_none() {
            self.policy = Some(cx.new(|cx| {
                crate::java::policy::Policy::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.row.instance.id.clone(),
                    w,
                    cx,
                )
            }))
        }
        if self.login.is_none() {
            self.login = Some(cx.new(|cx| {
                crate::accounts::policy::Policy::new(
                    self.service.clone(),
                    self.runtime.clone(),
                    self.row.instance.id.clone(),
                    self.owner.clone(),
                    w,
                    cx,
                )
            }));
        }
        self.tab = Section::Settings;
        cx.notify()
    }

    fn read_mods(&mut self, toggle: Option<(String, bool)>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let svc = self.service.clone();
        let id = self.row.instance.id.clone();
        let task = self.runtime.spawn_blocking(move || {
            if let Some((row_id, enabled)) = toggle {
                svc.set_local_mod_enabled(SetLocalModEnabledRequest {
                    instance_id: id.clone(),
                    row_id,
                    enabled,
                })?;
            }
            svc.list_local_mods(ListLocalModsRequest { instance_id: id })
        });
        cx.spawn(async move |v, cx| {
            let result = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |m, cx| {
                m.busy = false;
                match result {
                    Ok(list) => m.list = Some(list),
                    Err(e) => m.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn folder(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let id = self.row.instance.id.clone();
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            let d = svc.instance_directories(&id).map_err(|e| e.message)?;
            let p = match kind {
                "mods" => d.writable_dir.join("mods"),
                "saves" => d.writable_dir.join("saves"),
                _ => d.version_dir,
            };
            if p.is_dir() {
                Ok(p)
            } else {
                Err(format!("目录不存在或不可访问：{}", p.display()))
            }
        });
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                match result {
                    Ok(p) => cx.open_with_system(&p),
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
}
impl Render for Manage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let muted = t.muted_foreground;
        let rule = t.border;
        let row = &self.row;
        let mut body = div().flex_1().min_w_0().flex().flex_col().gap_3();
        if self.tab == Section::Settings {
            body = body
                .child(
                    div().flex().justify_end().child(
                        Button::new("view-launch-defaults")
                            .ghost()
                            .label("查看全局默认值")
                            .on_click(cx.listener(|s, _, w, cx| {
                                let _ = s.owner.update(cx, |owner, cx| {
                                    owner.show_preferences(w, cx);
                                    if owner.page == Page::Settings
                                        && let Some(p) = &owner.settings_page
                                    {
                                        p.update(cx, |panel, cx| panel.show_game_defaults(cx));
                                    }
                                });
                            })),
                    ),
                )
                .child(self.policy.as_ref().expect("settings opened").clone())
                .children(self.login.clone())
                .children(self.launch.clone());
        } else if self.tab == Section::Archive {
            body = body.children(self.archive.clone());
        } else if self.tab == Section::Overview {
            let name = row.instance.play_note.clone();
            body = body
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("游戏文件夹"),
                )
                .child(
                    div().flex().flex_wrap().gap_2().children(
                        [
                            ("version", "版本文件夹"),
                            ("saves", "存档文件夹"),
                            ("mods", "Mod 文件夹"),
                        ]
                        .map(|(k, label)| {
                            Button::new(k)
                                .outline()
                                .label(label)
                                .on_click(cx.listener(move |s, _, _, cx| s.folder(k, cx)))
                        }),
                    ),
                )
                .child(
                    div()
                        .mt_3()
                        .border_t_1()
                        .border_color(rule)
                        .pt_3()
                        .children(name.clone())
                        .child(
                            Button::new("write-note")
                                .ghost()
                                .label(if name.is_some() {
                                    "编辑便签"
                                } else {
                                    "写张便签"
                                })
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let _ = s.owner.update(cx, |d, cx| {
                                        d.open_note(
                                            s.row.instance.id.clone(),
                                            s.row.instance.play_note.clone(),
                                            w,
                                            cx,
                                        )
                                    });
                                })),
                        ),
                );
        } else {
            body = body.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("本地 Mod"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("browse-instance-mods")
                                    .outline()
                                    .label("查找适配 Mod")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let id = s.row.instance.id.clone();
                                        let _ = s.owner.update(cx, |d, cx| {
                                            d.browse_mods_for_instance(&id, w, cx)
                                        });
                                    })),
                            )
                            .child(
                                Button::new("refresh-mods")
                                    .ghost()
                                    .label("刷新")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.read_mods(None, cx))),
                            ),
                    ),
            );
            if let Some(list) = &self.list {
                body = body
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(list.mods_dir.display().to_string()),
                    )
                    .children(list.issues.iter().map(|i| div().child(i.message.clone())));
                if list.rows.is_empty() {
                    body = body.child(
                        div()
                            .py_4()
                            .text_color(muted)
                            .child("当前实例还没有本地 Mod。"),
                    );
                }
                for row in &list.rows {
                    let key = row.row_id.clone();
                    let enabled = row.enabled;
                    body = body.child(
                        div()
                            .border_t_1()
                            .border_color(rule)
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div().font_weight(FontWeight::SEMIBOLD).child(
                                            if cx
                                                .global::<crate::preferences::Preferences>()
                                                .mod_file_first
                                            {
                                                row.file_name.clone()
                                            } else {
                                                row.metadata.name.clone()
                                            },
                                        ),
                                    )
                                    .child(
                                        div().text_sm().text_color(muted).child(
                                            if cx
                                                .global::<crate::preferences::Preferences>()
                                                .mod_file_first
                                            {
                                                row.metadata.name.clone()
                                            } else {
                                                row.file_name.clone()
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!("mod-{key}")))
                                    .outline()
                                    .disabled(self.busy)
                                    .label(if enabled { "停用" } else { "启用" })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.read_mods(Some((key.clone(), !enabled)), cx)
                                    })),
                            ),
                    );
                }
            } else if self.busy {
                body = body.child("正在读取本地 Mod…")
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div().child(
                    Button::new("back-instance")
                        .ghost()
                        .label(match self.owner.upgrade().map(|e| e.read(cx).manage_from) {
                            Some(Page::Library) => "返回实例库",
                            Some(Page::Java) => "返回 Java 环境",
                            Some(Page::Diagnostics) => "返回运行与诊断",
                            _ => "返回开始游戏",
                        })
                        .on_click(cx.listener(|s, _, w, cx| {
                            let _ = s.owner.update(cx, |d, cx| {
                                let focus = d.return_focus.take();
                                if d.return_to_visit(d.manage_from, w, cx) {
                                    if let Some(f) = focus {
                                        w.on_next_frame(move |w, cx| f.focus(w, cx))
                                    }
                                    return;
                                }
                                d.return_focus = focus;
                                d.page = d.manage_from;
                                if d.page == Page::Java {
                                    d.open_java(w, cx)
                                }
                                let offset = d.manage_scroll;
                                let scroll = d.scroll.clone();
                                let focus = d.return_focus.take();
                                w.on_next_frame(move |w, cx| {
                                    scroll.set_offset(offset);
                                    if let Some(f) = focus {
                                        f.focus(w, cx)
                                    }
                                    w.refresh()
                                });

                                cx.notify()
                            });
                        })),
                ),
            )
            .child(
                div()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rule)
                    .child(
                        img(self.landscape.clone())
                            .w_full()
                            .h(px(57.))
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        div()
                            .p_4()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(img(row.art.clone()).size(px(48.)))
                            .child(
                                div()
                                    .child(
                                        div()
                                            .text_size(px(26.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(row.instance.name.clone()),
                                    )
                                    .child(div().text_color(muted).child(subtitle(&row.instance))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_5()
                    .child(
                        div()
                            .w(px(132.))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(
                                [
                                    (Section::Overview, "概览"),
                                    (Section::Settings, "设置"),
                                    (Section::Mods, "Mod 管理"),
                                    (Section::Archive, "导出"),
                                ]
                                .map(|(tab, label)| {
                                    Button::new(label)
                                        .ghost()
                                        .justify_start()
                                        .when(self.tab == tab, |b| b.bg(t.accent))
                                        .label(label)
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            if tab == Section::Settings {
                                                s.show_settings(w, cx);
                                                return;
                                            }
                                            if tab == Section::Archive && s.archive.is_none() {
                                                s.archive = Some(cx.new(|cx| {
                                                    super::archive::Panel::new(
                                                        s.archives.clone(),
                                                        s.row.instance.id.clone(),
                                                        s.row.instance.name.clone(),
                                                        cx,
                                                    )
                                                }));
                                            }
                                            s.tab = tab;
                                            if tab == Section::Mods && s.list.is_none() {
                                                s.read_mods(None, cx)
                                            }
                                            cx.notify()
                                        }))
                                }),
                            ),
                    )
                    .child(body),
            )
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_color(t.danger).child(e)),
            )
    }
}
