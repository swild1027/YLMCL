use super::{muted, section, title};
use crate::transfers::bytes;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    *,
};
use std::{path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::{
    AppService, CacheCleanup, CacheCleanupResult, CacheReview,
    storage_center::{Area, StorageLocation},
};
mod storage;

pub(super) struct Tools {
    owner: WeakEntity<crate::Desktop>,
    automatic:Option<bool>,
    confirm_auto:bool,
    setting_sharing:bool,
    adding_root:bool,
    sharing_note:Option<String>,
    waiting_for_games:Option<Subscription>,
    volume: Option<&'static str>,
    svc: Arc<AppService>,
    rt: Handle,
    root: PathBuf,
    screen: Option<bool>,
    entries: Vec<StorageLocation>,
    usage: std::collections::BTreeMap<usize, Result<ylmcl_app::storage_center::Usage, String>>,
    locations_view: storage::Group,
    attention:Option<Area>,
    expanded: Option<usize>,
    impact: Option<storage::Impact>,
    pending: Option<(Area, Option<PathBuf>)>,
    cleanup: Option<(CacheCleanup, String, PathBuf)>,
    status: Option<String>,
    key: Option<Entity<InputState>>,
    busy_key: bool,
    reading: bool,
    seq: u64,
    error: Option<String>,
    notice: Option<&'static str>,
}
impl Tools {
    pub(super) fn new(
        svc: Arc<AppService>,
        rt: Handle,
        root: PathBuf,
        owner: WeakEntity<crate::Desktop>,
    ) -> Self {
        Self {
            owner,
            automatic:None,confirm_auto:false,setting_sharing:false,adding_root:false,sharing_note:None,waiting_for_games:None,
            volume: None,
            svc,
            rt,
            root,
            screen: None,
            entries: vec![],
            usage: Default::default(),
            locations_view: Default::default(),
            attention:None,
            expanded: Some(0),
            impact: None,
            pending: None,
            cleanup: None,
            status: None,
            key: None,
            busy_key: false,
            reading: false,
            seq: 0,
            error: None,
            notice: None,
        }
    }
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.screen = None;
        self.confirm_auto=false;
        self.waiting_for_games=None;
        self.sharing_note=None;
        self.impact = None;
        self.locations_view = Default::default();
        self.attention=None;
        self.expanded = Some(0);
        self.cleanup = None;
        self.pending = None;
        self.status = None;
        self.key = None;
        self.error = None;
        self.notice = None;
        self.reading = false;
        cx.notify()
    }
    pub(super) fn review_locations(&mut self,area:Area,cx:&mut Context<Self>){
        self.leave(cx);
        self.attention=Some(area);
        self.locations_view=storage::Group::Attention;
        self.locations(cx);
    }
    pub(super) fn locations(&mut self, cx: &mut Context<Self>) {
        if self.screen == Some(false) {
            return;
        }
        self.screen = Some(false);
        self.key = None;
        self.read(cx)
    }
    pub(super) fn refresh_locations(&mut self, cx: &mut Context<Self>) {
        if self.screen == Some(false) {
            self.seq += 1;
            self.reading = false;
            self.read(cx);
        }
    }
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        self.error = None;
        let expanded = self
            .expanded
            .and_then(|i| self.entries.get(i))
            .map(|entry| (entry.area, entry.previous, entry.path.clone()));
        self.volume = None;
        self.entries.clear();
        self.impact = None;
        let seq = self.seq;
        let svc = self.svc.clone();
        self.usage.clear();
        self.cleanup = None;
        self.pending = None;
        let t = self.rt.spawn_blocking(move || {
            let entries = svc.storage_locations().map_err(|e| e.message)?;
            let volume = entries
                .iter()
                .find(|e| e.area == Some(Area::Instances) && !e.previous && e.online)
                .and_then(|e| ylmcl_storage::deployment::directory_volume(&e.path));
            let policy=svc.automatic_sharing().map_err(|e|e.message);
            Ok::<_, String>((entries, volume,policy))
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.seq != seq {
                    return;
                }
                s.reading = false;
                match r {
                    Ok((v, volume,policy)) => {
                        if !s.setting_sharing{s.automatic=policy.as_ref().ok().copied();if let Err(e)=policy{s.sharing_note=Some(e);}}
                        s.volume = volume;
                        s.entries = v;
                        if let Some((area, previous, path)) = expanded {
                            s.expanded = s.entries.iter().position(|entry| {
                                entry.area == area
                                    && entry.previous == previous
                                    && (area.is_some() && !previous || entry.path == path)
                            });
                        }
                        s.regroup();
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn credentials(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.screen = Some(true);
        if self.key.is_none() {
            self.key = Some(cx.new(|cx| {
                InputState::new(w, cx)
                    .masked(true)
                    .placeholder("输入 CurseForge API Key")
            }))
        }
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy_key {
            return;
        }
        let Some(input) = &self.key else { return };
        let key = input.read(cx).value().trim().to_owned();
        if key.is_empty() {
            self.error = Some("请先输入 API Key。".into());
            cx.notify();
            return;
        }
        self.busy_key = true;
        self.notice = None;
        self.error = None;
        self.key = None;
        self.credentials(w, cx);
        let seq = self.seq;
        let svc = self.svc.clone();
        let t = self
            .rt
            .spawn(async move { svc.configure_curseforge(&key).await.map_err(|e| e.message) });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.busy_key = false;
                if s.seq == seq {
                    match r {
                        Ok(()) => s.notice = Some("密钥已加密保存，可在下载中心使用 CurseForge。"),
                        Err(e) => s.error = Some(e),
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Tools {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = if self.screen == Some(true) {
            section(cx)
        } else {
            crate::ui::column()
        };
        if self.screen == Some(true) {
            d = d
                .child(title("CurseForge"))
                .child(muted(
                    "密钥验证后加密保存在当前 Windows 用户下。在下载中心切换资源来源。",
                    cx,
                ))
                .child("CurseForge API Key");
            if let Some(e) = &self.key {
                d = d.child(
                    div().max_w(px(480.)).child(
                        Input::new(e)
                            .aria_label("CurseForge API Key")
                            .disabled(self.busy_key),
                    ),
                )
            }
            d = d.child(
                div().child(
                    Button::new("configure-cf")
                        .primary()
                        .label(if self.busy_key {
                            "正在验证…"
                        } else {
                            "验证并保存"
                        })
                        .disabled(self.busy_key)
                        .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                ),
            );
        } else {
            return self.storage(d, cx);
        }
        d.children(
            self.error
                .clone()
                .map(|e| div().text_sm().text_color(cx.theme().danger).child(e)),
        )
        .children(self.notice.map(|n| muted(n, cx)))
    }
}
