use super::*;
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::component::Icon;
use ylmcl_contract::GetVersionSettingsRequest;
pub(crate) struct Policy {
    svc: Arc<AppService>,
    rt: Handle,
    id: String,
    owner: WeakEntity<Desktop>,
    win: AnyWindowHandle,
    mode: Picker,
    account: Picker,
    before: Option<Option<VersionLogin>>,
    draft: Option<VersionLogin>,
    accounts: Result<Vec<AccountSummary>, String>,
    busy: bool,
    read_seq: u64,
    account_revision: u64,
    error: Option<String>,
    notice: Option<String>,
    _subs: Vec<Subscription>,
}
impl Policy {
    pub(crate) fn new(
        svc: Arc<AppService>,
        rt: Handle,
        id: String,
        owner: WeakEntity<Desktop>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mode = picker::new(w, cx);
        let account = picker::new(w, cx);
        let subs = vec![
            cx.subscribe(&mode, |s: &mut Self, _, Confirm(k): &Confirm, cx| {
                s.draft = match k.as_str() {
                    "offline" => Some(VersionLogin::Offline),
                    "online" => Some(VersionLogin::Online { account_id: None }),
                    _ => None,
                };
                s.changed(cx)
            }),
            cx.subscribe(&account, |s, _, Confirm(k): &Confirm, cx| {
                if matches!(s.draft, Some(VersionLogin::Online { .. })) {
                    s.draft = Some(VersionLogin::Online {
                        account_id: (!k.is_empty()).then(|| k.clone()),
                    });
                    s.changed(cx)
                }
            }),
        ];
        let mut s = Self {
            svc,
            rt,
            id,
            owner,
            win: w.window_handle(),
            mode,
            account,
            before: None,
            draft: None,
            accounts: Ok(vec![]),
            busy: false,
            read_seq: 0,
            account_revision: 0,
            error: None,
            notice: None,
            _subs: subs,
        };
        s.load(cx);
        s
    }
    pub(crate) fn rebind(&mut self, w: &Window) {
        self.win = w.window_handle()
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.read_seq += 1;
        let seq = self.read_seq;
        let rev = self.account_revision;
        self.busy = true;
        self.error = None;
        self.notice = None;
        let svc = self.svc.clone();
        let id = self.id.clone();
        let t = self.rt.spawn_blocking(move || {
            let current = svc
                .version_settings(&GetVersionSettingsRequest { instance_id: id })
                .map(|r| r.settings.login)
                .map_err(|e| e.message);
            let list = svc.accounts().map(|r| r.accounts).map_err(|e| e.message);
            (current, list)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await;
            let _ = v.update(cx, |s, cx| {
                if s.read_seq != seq {
                    return;
                }
                s.busy = false;
                match r {
                    Ok((current, accounts)) => {
                        if rev == s.account_revision {
                            s.accounts = accounts
                        }
                        match current {
                            Ok(j) => {
                                s.draft = j.clone();
                                s.before = Some(j)
                            }
                            Err(e) => {
                                s.before = None;
                                s.error = Some(e)
                            }
                        }
                    }
                    Err(e) => {
                        s.before = None;
                        s.error = Some(e.to_string())
                    }
                }
                s.schedule_sync(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(crate) fn accounts_changed(
        &mut self,
        accounts: Result<Vec<AccountSummary>, String>,
        cx: &mut Context<Self>,
    ) {
        self.account_revision += 1;
        self.accounts = accounts;
        self.schedule_sync(cx);
        cx.notify()
    }
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.error = None;
        self.schedule_sync(cx);
        cx.notify()
    }
    fn schedule_sync(&self, cx: &mut Context<Self>) {
        let v = cx.weak_entity();
        let win = self.win;
        cx.defer(move |cx| {
            let _ = win.update(cx, |_, w, cx| v.update(cx, |s, cx| s.sync(w, cx)));
        })
    }
    fn sync(&self, w: &mut Window, cx: &mut Context<Self>) {
        let k = match self.draft {
            Some(VersionLogin::Online { .. }) => "online",
            Some(VersionLogin::Offline) => "offline",
            _ => "inherit",
        }
        .to_string();
        picker::sync(
            &self.mode,
            [
                ("inherit", "跟随启动器"),
                ("offline", "离线登录"),
                ("online", "正版登录"),
            ]
            .map(|(k, l)| Choice::new(k, l, ""))
            .to_vec(),
            Some(&k),
            w,
            cx,
        );
        let selected = match &self.draft {
            Some(VersionLogin::Online { account_id }) => account_id.clone().unwrap_or_default(),
            _ => String::new(),
        };
        let mut rows = vec![Choice::new("", "使用启动器当前账号", "此实例需要在线账号")];
        if let Ok(all) = &self.accounts {
            for a in all.iter().filter(|a| !a.account_id.starts_with("offline-")) {
                rows.push(Choice::new(
                    &a.account_id,
                    &a.player_name,
                    format!(
                        "{}{}",
                        kind(&a.account_id),
                        if a.needs_reauth {
                            " · 需重新授权"
                        } else {
                            ""
                        }
                    ),
                ))
            }
        }
        if !selected.is_empty() && !rows.iter().any(|r| r.value == selected) {
            rows.push(Choice::new(
                &selected,
                "已保存账号不可用",
                "不会自动改选另一账号",
            ))
        }
        picker::sync(&self.account, rows, Some(&selected), w, cx);
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.before.clone() else {
            return;
        };
        if self.busy || old == self.draft {
            return;
        }
        self.busy = true;
        self.error = None;
        let id = self.id.clone();
        let next = self.draft.clone();
        let svc = self.svc.clone();
        let owner = self.owner.clone();
        let t = self.rt.spawn_blocking(move || {
            svc.save_instance_login_policy(&id, old, next)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            if r.is_ok() {
                let _ = owner.update(cx, |d, cx| {
                    d.refresh_player(None);
                    cx.notify()
                });
            }
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(value) => {
                        s.before = Some(value.clone());
                        s.draft = value;
                        s.notice = Some("已保存此实例的登录方式。".into())
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Policy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Icon::from(assets::IconName::UserRound)
                    .size(px(17.))
                    .text_color(cx.theme().primary),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(crate::settings::title("启动身份"))
                    .child(crate::settings::muted(
                        "只影响这个实例，不改变启动器的默认账号。",
                        cx,
                    )),
            );
        let mut d = crate::settings::section(cx).p_4().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(heading)
                .when(self.before.is_some(), |d| {
                    d.child(
                        div().w(rems(16.)).max_w_full().h(px(36.)).child(
                            Field::new(&self.mode)
                                .accessibility_label("版本登录方式")
                                .disabled(self.busy),
                        ),
                    )
                }),
        );
        if self.before.is_some() {
            if let Some(VersionLogin::Online { .. }) = &self.draft {
                d = d.child(
                    div()
                        .max_w(rems(26.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_sm().child("正版账号"))
                        .child(
                            div().h(px(36.)).child(
                                Field::new(&self.account)
                                    .accessibility_label("版本正版账号")
                                    .disabled(self.busy || self.accounts.is_err()),
                            ),
                        ),
                );
                if let Err(e) = &self.accounts {
                    d = d.child(div().text_color(cx.theme().danger).child(e.clone()))
                }
            }
        } else if self.busy {
            d = d.child("正在读取登录设置…")
        }
        let dirty = self.before.as_ref().is_some_and(|b| b != &self.draft);
        let retry = self.error.is_some() || self.accounts.is_err();
        d.children(
            self.error
                .clone()
                .map(|e| div().text_color(cx.theme().danger).child(e)),
        )
        .children(self.notice.clone())
        .when(dirty || retry, |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .when(retry, |d| {
                        d.child(
                            Button::new("reload-login-policy")
                                .outline()
                                .label("重新读取登录设置")
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                        )
                    })
                    .when(dirty, |bar| {
                        bar.child(
                            Button::new("discard-login")
                                .ghost()
                                .label("放弃登录更改")
                                .disabled(!dirty || self.busy)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.draft = s.before.clone().flatten();
                                    s.changed(cx);
                                    picker::focus(&s.mode, w, cx);
                                })),
                        )
                        .child(
                            Button::new("save-version-login")
                                .primary()
                                .label("保存登录方式")
                                .disabled(!dirty || self.busy)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    picker::focus(&s.mode, w, cx);
                                    s.save(cx);
                                })),
                        )
                    }),
            )
        })
    }
}
