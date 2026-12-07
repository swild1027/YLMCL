//! UI receives only account summaries, an explicit role-choice ticket or the
//! user-facing device code. Refresh/access tokens never enter the view.
pub(crate) mod policy;
mod signin;
mod view;
#[cfg(all(test, feature = "headless-ui"))]
mod tests;
use crate::{Desktop, player::Shelf};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{collections::HashMap, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    AccountSummary, AccountTargetRequest, AccountsResponse, AppearanceTarget, AuthAttemptSnapshot,
    AuthAttemptTargetRequest, AuthState, LittleSkinProfile, VersionLogin,
};
pub(crate) fn kind(id: &str) -> &'static str {
    if id.starts_with("offline-") {
        "离线身份"
    } else if id.starts_with("littleskin-") {
        "LittleSkin"
    } else {
        "微软正版"
    }
}
impl Shelf {
    pub(crate) fn appearance(&self) -> Result<AppearanceTarget, &str> {
        let a = self.accounts.as_ref().map_err(String::as_str)?;
        Ok(a.selected_account_id
            .clone()
            .map(AppearanceTarget::Account)
            .or_else(|| {
                self.current()
                    .map(|r| AppearanceTarget::Instance(r.instance.id.clone()))
            })
            .unwrap_or(AppearanceTarget::Offline))
    }
    pub(crate) fn launch_identity_label(&self) -> String {
        let Some(row) = self.current() else {
            return "尚未选择实例".into();
        };
        let Ok(a) = &self.accounts else {
            return "账号状态不可用，请刷新后再启动。".into();
        };
        let Ok(login) = &self.login else {
            return "暂未确认此实例的启动身份。".into();
        };
        use VersionLogin::*;
        if login.as_ref() == Some(&Offline) {
            return format!("本次使用：{} · 实例离线身份", row.instance.identity.name);
        }
        let pinned = if let Some(Online {
            account_id: Some(id),
        }) = login
        {
            Some(id)
        } else {
            a.selected_account_id.as_ref()
        };
        if let Some(ac) = pinned.and_then(|id| a.accounts.iter().find(|ac| &ac.account_id == id)) {
            if matches!(login, Some(Online { .. })) && ac.account_id.starts_with("offline-") {
                return "此实例需要在线账号，请检查登录方式。".into();
            }
            return format!(
                "本次使用：{} · {}{}",
                ac.player_name,
                kind(&ac.account_id),
                if ac.needs_reauth {
                    " · 需重新登录"
                } else {
                    ""
                }
            );
        }
        if matches!(login, Some(Online { .. })) || pinned.is_some() {
            "已选账号不可用，请检查登录方式。".into()
        } else {
            format!("本次使用：{} · 离线", row.instance.identity.name)
        }
    }
}
impl Desktop {
    fn accept_accounts(
        &mut self,
        accounts: Result<AccountsResponse, String>,
        cx: &mut Context<Self>,
    ) {
        self.accounts_epoch += 1;
        if let Some(m) = &self.manager {
            m.update(cx, |m, cx| {
                m.accounts_changed(
                    accounts
                        .as_ref()
                        .map(|a| a.accounts.clone())
                        .map_err(Clone::clone),
                    cx,
                )
            })
        }
        if let Some(shelf) = &mut self.shelf {
            shelf.accounts = accounts;
            let target = shelf.appearance().ok();
            self.portrait.update(cx, |p, cx| match target {
                Some(t) => p.select(t, cx),
                None => p.clear_target(cx),
            });
        } else {
            self.refresh_player(None)
        }
        cx.notify()
    }
    pub(crate) fn open_accounts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) || self.account_overlay {
            return;
        }
        let service = self.service.clone();
        let rt = self.runtime.clone();
        let owner = cx.weak_entity();
        let instance = self
            .shelf
            .as_ref()
            .and_then(|s| s.current())
            .map(|r| r.instance.identity.name.clone())
            .unwrap_or_else(|| "Player".into());
        let trigger = w
            .focused(cx)
            .unwrap_or_else(|| self.account_trigger.clone());
        if self.sidebar_poster.is_none() {
            self.sidebar_poster = self.portrait.read(cx).current_frame();
        }
        self.account_overlay = true;
        self.portrait.update(cx, |p, cx| p.set_visible(false, cx));
        let panel = cx.new(|cx| Panel::new(service, rt, owner.clone(), instance, w, cx));
        w.open_dialog(cx, move |d, _, cx| {
            let v = panel.clone();
            let t = trigger.clone();
            let closable = !v.read(cx).writing;
            d.centered()
                .entrance(component::dialog::DialogEntrance::FadeSlide)
                .w(px(690.))
                .bg(cx.theme().secondary)
                .p_0()
                .pt(px(18.))
                .pl(px(20.))
                .title("账号管理")
                .keyboard(closable)
                .close_button(closable)
                .overlay_closable(closable)
                .child(panel.clone())
                .on_close(move |_, w, cx| {
                    v.update(cx, |p, cx| p.leave(cx));
                    let t = t.clone();
                    w.defer(cx, move |w, cx| t.focus(w, cx));
                })
        });
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Microsoft,
    Profiles,
}
enum Edit {
    Choose(Option<String>),
    Create(String),
    Remove(String),
}
enum Face {
    Loading,
    Ready(Arc<RenderImage>),
    Unavailable,
}
struct Panel {
    svc: Arc<AppService>,
    rt: Handle,
    owner: WeakEntity<Desktop>,
    instance: String,
    win: AnyWindowHandle,
    accounts: Option<AccountsResponse>,
    loading: bool,
    read_seq: u64,
    writing: bool,
    error: Option<String>,
    notice: Option<String>,
    screen: Screen,
    add_offline: bool,
    little: bool,
    removing: Option<String>,
    name: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    epoch: u64,
    closed: bool,
    device: Option<AuthAttemptSnapshot>,
    starting: bool,
    observation: Option<Task<()>>,
    profiles: Option<(String, Vec<LittleSkinProfile>)>,
    faces: HashMap<String, Face>,
    face_slots: Arc<tokio::sync::Semaphore>,
    _pass: Subscription,
    _input: Vec<Subscription>,
}
impl Panel {
    fn new(
        svc: Arc<AppService>,
        rt: Handle,
        owner: WeakEntity<Desktop>,
        instance: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("3–16 位英文字母、数字或下划线"));
        let user = cx.new(|cx| InputState::new(w, cx).placeholder("邮箱或角色名"));
        let (password, pass_sub) = Self::password_field(w, cx);
        let mut subs = vec![];
        for i in [&name, &user] {
            subs.push(cx.subscribe(i, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }))
        }
        subs.push(
            cx.subscribe_in(&name, w, |s: &mut Self, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) && s.add_offline {
                    s.add(cx)
                }
            }),
        );

        let mut s = Self {
            svc,
            rt,
            owner,
            instance,
            win: w.window_handle(),
            accounts: None,
            loading: false,
            read_seq: 0,
            writing: false,
            error: None,
            notice: None,
            screen: Screen::List,
            add_offline: false,
            little: false,
            removing: None,
            name,
            user,
            password,
            epoch: 0,
            closed: false,
            device: None,
            starting: false,
            observation: None,
            profiles: None,
            faces: HashMap::new(),
            face_slots: Arc::new(tokio::sync::Semaphore::new(3)),
            _pass: pass_sub,
            _input: subs,
        };
        cx.on_release(|s, cx| s.leave(cx)).detach();
        s.refresh(cx);
        s
    }
    fn password_field(
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let i = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("LittleSkin 密码")
        });
        let sub = cx.subscribe_in(&i, w, |s: &mut Self, _, e: &InputEvent, w, cx| match e {
            InputEvent::PressEnter { .. } if s.little => s.start_little(w, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        (i, sub)
    }
    fn fresh_password(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        (self.password, self._pass) = Self::password_field(w, cx)
    }
    fn apply_snapshot(&mut self, a: AccountsResponse, cx: &mut Context<Self>) {
        let _ = self
            .owner
            .update(cx, |d, cx| d.accept_accounts(Ok(a.clone()), cx));
        self.faces.retain(|k, f| {
            let keep = a.accounts.iter().any(|r| &r.account_id == k);
            if !keep && let Face::Ready(im) = f {
                crate::portrait::retire_image(im.clone(), cx)
            }
            keep
        });
        for row in &a.accounts {
            if !self.faces.contains_key(&row.account_id) {
                self.face(row.account_id.clone(), cx)
            }
        }
        self.accounts = Some(a);
        cx.notify()
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.read_seq += 1;
        let seq = self.read_seq;
        self.loading = true;
        self.error = None;
        let svc = self.svc.clone();
        let t = self
            .rt
            .spawn_blocking(move || svc.accounts().map_err(|e| e.message));
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.closed || seq != s.read_seq {
                    return;
                }
                s.loading = false;
                match r {
                    Ok(a) => s.apply_snapshot(a, cx),
                    Err(e) => {
                        s.accounts = None;
                        s.error = Some(e.clone());
                        let _ = s.owner.update(cx, |d, cx| d.accept_accounts(Err(e), cx));
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn face(&mut self, id: String, cx: &mut Context<Self>) {
        self.faces.insert(id.clone(), Face::Loading);
        let svc = self.svc.clone();
        let rt = self.rt.clone();
        let slots = self.face_slots.clone();
        let epoch_id = id.clone();
        cx.spawn(async move |view, cx| {
            let Ok(_permit) = slots.acquire_owned().await else {
                return;
            };
            if !view
                .read_with(cx, |s, _| !s.closed && s.faces.contains_key(&id))
                .unwrap_or(false)
            {
                return;
            }
            if !id.starts_with("offline-") {
                let cached = svc.clone();
                let key = id.clone();
                let t = rt.spawn_blocking(move || {
                    cached
                        .cached_equipped_skin(key)
                        .ok()
                        .flatten()
                        .and_then(|a| crate::portrait::account_face(a).ok())
                });
                if let Ok(Some(im)) = t.await {
                    let _ = view.update(cx, |s, cx| s.set_face(&id, Some(im), cx));
                }
            }
            let key = id.clone();
            let t = rt.spawn(async move {
                let snapshot = if key.starts_with("offline-") {
                    tokio::task::spawn_blocking(move || {
                        svc.local_appearance(AppearanceTarget::Account(key), false)
                    })
                    .await
                    .ok()?
                    .ok()?
                } else {
                    svc.equipped_account_skin(key).await.ok()?
                };
                crate::portrait::account_face(snapshot).ok()
            });
            let im = t.await.ok().flatten();
            let _ = view.update(cx, |s, cx| s.set_face(&epoch_id, im, cx));
        })
        .detach()
    }
    fn set_face(&mut self, id: &str, im: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        let Some(f) = self.faces.get_mut(id) else {
            return;
        };
        if let Some(im) = im {
            if let Face::Ready(old) = std::mem::replace(f, Face::Ready(im)) {
                crate::portrait::retire_image(old, cx)
            }
        } else if !matches!(f, Face::Ready(_)) {
            *f = Face::Unavailable
        }
        cx.notify()
    }
    fn valid_name(&self, cx: &App) -> bool {
        let n = self.name.read(cx).value();
        (3..=16).contains(&n.trim().len())
            && n.trim()
                .bytes()
                .all(|b| b == b'_' || b.is_ascii_alphanumeric())
    }
    fn add(&mut self, cx: &mut Context<Self>) {
        if !self.valid_name(cx) {
            self.error = Some("离线玩家名需要 3–16 位英文字母、数字或下划线。".into());
            cx.notify();
            return;
        }
        self.edit(
            Edit::Create(self.name.read(cx).value().trim().to_owned()),
            cx,
        )
    }
    fn edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        if self.writing || self.loading || self.closed {
            return;
        }
        self.read_seq += 1;
        self.writing = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let t = self.rt.spawn_blocking(move || {
            let (r, n) = match edit {
                Edit::Choose(Some(account_id)) => (
                    svc.select_account(&AccountTargetRequest { account_id }),
                    "已更新默认启动身份。",
                ),
                Edit::Choose(None) => (svc.clear_account_selection(), "已改为跟随实例身份。"),
                Edit::Create(n) => (svc.create_offline_account(&n), "已添加并选中离线账号。"),
                Edit::Remove(account_id) => (
                    svc.remove_account(&AccountTargetRequest { account_id }),
                    "已从本机移除账号。",
                ),
            };
            r.map(|a| (a, n)).map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                if s.closed {
                    return;
                }
                match r {
                    Ok((a, n)) => {
                        s.removing = None;
                        s.add_offline = false;
                        s.screen = Screen::List;
                        s.device = None;
                        s.notice = Some(n.into());
                        s.apply_snapshot(a, cx)
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn leave(&mut self, cx: &mut App) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.invalidate();
        let _ = self.owner.update(cx, |d, cx| {
            d.account_overlay = false;
            if let Some(im) = d.sidebar_poster.take() {
                crate::portrait::retire_image(im, cx)
            }
            let show = d.page != crate::Page::Operator;
            d.portrait.update(cx, |p, cx| p.set_visible(show, cx));
            cx.notify()
        });
        for (_, f) in self.faces.drain() {
            if let Face::Ready(im) = f {
                crate::portrait::retire_image(im, cx)
            }
        }
    }
    fn reset(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.invalidate();
        self.fresh_password(w, cx);
        self.screen = Screen::List;
        self.starting = false;
        self.error = None;
        self.notice = None;
        cx.notify()
    }
    fn invalidate(&mut self) {
        self.epoch += 1;
        self.observation = None;
        if let Some(a) = self.device.take().filter(|a| !a.state.is_terminal()) {
            let _ = self.svc.cancel_auth(&AuthAttemptTargetRequest {
                attempt_id: a.attempt_id,
            });
        }
        if let Some((id, _)) = self.profiles.take() {
            let _ = self.svc.abandon_littleskin_profile(&id);
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.invalidate()
    }
}
