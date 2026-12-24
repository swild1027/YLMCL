use super::*;
use ylmcl_contract::{
    LittleSkinLogin, SelectLittleSkinProfileRequest, StartAuthRequest, StartLittleSkinRequest,
};

impl Panel {
    pub(super) fn start_ms(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.starting || self.closed {
            return;
        }
        self.invalidate();
        let epoch = self.epoch;
        self.screen = Screen::Microsoft;
        self.add_offline = false;
        self.little = false;
        self.starting = true;
        self.error = None;
        self.notice = None;
        let svc = self.svc.clone();
        let cleanup = svc.clone();
        let t = self.rt.spawn(async move {
            svc.start_auth(StartAuthRequest::default())
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            match t.await.map_err(|e| e.to_string()).and_then(|r| r) {
                Ok(a) => {
                    let id = a.attempt_id.clone();
                    let terminal = a.state.is_terminal();
                    let kept = v
                        .update(cx, |s, cx| {
                            if s.closed || epoch != s.epoch {
                                return false;
                            }
                            s.starting = false;
                            let handoff = a.state == AuthState::WaitingForUser;
                            s.device = Some(a);
                            s.observe(cx);
                            if handoff {
                                let w = s.win;
                                let view = cx.weak_entity();
                                cx.defer(move |cx| {
                                    let _ = w.update(cx, |_, w, cx| {
                                        view.update(cx, |s, cx| {
                                            if !cfg!(test) && !s.closed && s.epoch == epoch && w.is_window_active()
                                            {
                                                s.handoff(true, true, w, cx)
                                            }
                                        })
                                    });
                                });
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    // A close can precede the first server response; cancel the actual engine
                    // attempt rather than just throwing away a future and orphaning its poller.
                    if !kept && !terminal {
                        let _ = cleanup.cancel_auth(&AuthAttemptTargetRequest { attempt_id: id });
                    }
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        if epoch == s.epoch && !s.closed {
                            s.starting = false;
                            s.error = Some(e);
                            cx.notify()
                        }
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
    fn observe(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.device.as_ref() else {
            return;
        };
        if a.state.is_terminal() {
            if a.state == AuthState::Succeeded {
                self.refresh(cx)
            }
            return;
        }
        let epoch = self.epoch;
        let svc = self.svc.clone();
        let id = a.attempt_id.clone();
        let mut interval = a.interval_seconds.max(1);
        self.observation = Some(cx.spawn(async move |v, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(interval))
                    .await;
                // Status reads only the safe in-memory snapshot; the engine owns all network polling.
                let r = svc.auth_status(&AuthAttemptTargetRequest {
                    attempt_id: id.clone(),
                });
                let done = v
                    .update(cx, |s, cx| {
                        if s.closed || s.epoch != epoch {
                            return true;
                        }
                        match r {
                            Ok(a) => {
                                let terminal = a.state.is_terminal();
                                let ok = a.state == AuthState::Succeeded;
                                interval = a.interval_seconds.max(1);
                                if s.device
                                    .as_ref()
                                    .is_some_and(|prior| prior.state != a.state)
                                {
                                    s.notice = None
                                }
                                s.device = Some(a);
                                if ok {
                                    s.refresh(cx)
                                }
                                cx.notify();
                                terminal
                            }
                            Err(e) => {
                                s.error = Some(e.message);
                                cx.notify();
                                true
                            }
                        }
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        }))
    }
    pub(super) fn cancel_ms(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.device.as_ref() else {
            return;
        };
        let id = a.attempt_id.clone();
        if a.state.is_terminal() {
            return;
        }
        self.epoch += 1;
        self.observation = None;
        self.notice = None;
        match self
            .svc
            .cancel_auth(&AuthAttemptTargetRequest { attempt_id: id })
        {
            Ok(a) => {
                let ok = a.state == AuthState::Succeeded;
                self.device = Some(a);
                if ok {
                    self.refresh(cx)
                }
            }
            Err(e) => self.error = Some(e.message),
        }
        cx.notify()
    }
    /// Resolve the current attempt immediately before each external effect. A
    /// stale display code, an expired attempt or an arbitrary URI cannot be used.
    fn waiting(&self) -> Result<AuthAttemptSnapshot, String> {
        let a = self.device.as_ref().ok_or("没有进行中的微软授权。")?;
        let live = self
            .svc
            .auth_status(&AuthAttemptTargetRequest {
                attempt_id: a.attempt_id.clone(),
            })
            .map_err(|e| e.message)?;
        if live.state != AuthState::WaitingForUser {
            return Err("本次授权已不再等待输入代码。".into());
        }
        if !ylmcl_desktop_host::is_microsoft_device_page(&live.verification_uri) {
            return Err("不是允许打开的微软设备授权页。".into());
        }
        Ok(live)
    }
    pub(super) fn handoff(&mut self, copy: bool, open: bool, w: &Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        let mut notes = vec![];
        self.error = None;
        if copy {
            match self.waiting().and_then(|a| copy_code(&a.user_code, w)) {
                Ok(()) => notes.push("授权代码已复制。"),
                Err(e) => self.error = Some(e),
            }
        }
        if open {
            match self.waiting() {
                Ok(a) => {
                    cx.open_url(&a.verification_uri);
                    notes.push("已请求系统浏览器打开微软授权页。");
                }
                Err(e) => self.error = Some(e),
            }
        }
        self.notice = (!notes.is_empty()).then(|| notes.join(""));
        cx.notify()
    }
    pub(super) fn start_little(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing || self.closed {
            return;
        }
        let username = self.user.read(cx).value().trim().to_owned();
        let password = self.password.read(cx).value().to_string();
        if username.is_empty() || password.is_empty() {
            self.error = Some("请填写 LittleSkin 用户名和密码。".into());
            cx.notify();
            return;
        }
        self.fresh_password(w, cx);
        self.invalidate();
        let epoch = self.epoch;
        self.writing = true;
        self.error = None;
        self.notice = None;
        let svc = self.svc.clone();
        let cleanup = svc.clone();
        let t = self.rt.spawn(async move {
            svc.start_littleskin(&StartLittleSkinRequest { username, password })
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let ticket = match &r {
                Ok(LittleSkinLogin::ChooseProfile { attempt_id, .. }) => Some(attempt_id.clone()),
                _ => None,
            };
            let kept = v
                .update(cx, |s, cx| {
                    if s.epoch != epoch || s.closed {
                        return false;
                    }
                    s.writing = false;
                    match r {
                        Ok(LittleSkinLogin::Ready { accounts }) => {
                            s.little = false;
                            s.notice = Some("LittleSkin 账号已添加。".into());
                            s.apply_snapshot(accounts, cx)
                        }
                        Ok(LittleSkinLogin::ChooseProfile {
                            attempt_id,
                            profiles,
                        }) => {
                            s.profiles = Some((attempt_id, profiles));
                            s.screen = Screen::Profiles;
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !kept && let Some(id) = ticket {
                let _ = cleanup.abandon_littleskin_profile(&id);
            }
        })
        .detach();
        cx.notify()
    }
    pub(super) fn choose_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let Some((attempt, profiles)) = &self.profiles else {
            return;
        };
        if !profiles.iter().any(|p| p.id == id) {
            return;
        }
        let request = SelectLittleSkinProfileRequest {
            attempt_id: attempt.clone(),
            profile_id: id,
        };
        self.writing = true;
        self.error = None;
        let svc = self.svc.clone();
        let epoch = self.epoch;
        let t = self.rt.spawn(async move {
            svc.select_littleskin_profile(&request)
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if epoch != s.epoch || s.closed {
                    return;
                }
                s.writing = false;
                s.profiles = None;
                s.screen = Screen::List;
                match r {
                    Ok(LittleSkinLogin::Ready { accounts }) => {
                        s.little = false;
                        s.notice = Some("LittleSkin 角色已添加。".into());
                        s.apply_snapshot(accounts, cx)
                    }
                    Ok(LittleSkinLogin::ChooseProfile {
                        attempt_id,
                        profiles,
                    }) => {
                        s.profiles = Some((attempt_id, profiles));
                        s.screen = Screen::Profiles;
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
#[cfg(windows)]
fn copy_code(code: &str, w: &Window) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if code.trim().is_empty() || code.chars().any(char::is_control) {
        return Err("没有可复制的有效授权代码。".into());
    }
    let handle = HasWindowHandle::window_handle(w).map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return Err("未取得授权窗口。".into());
    };
    ylmcl_desktop_host::device_clipboard::write_code(h.hwnd.get(), code)
        .map_err(|_| "无法访问剪贴板，请在微软页面手动输入代码。".into())
}
#[cfg(not(windows))]
fn copy_code(_: &str, _: &Window) -> Result<(), String> {
    Err("请在微软页面手动输入代码。".into())
}
