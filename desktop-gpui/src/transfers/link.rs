use super::*;
use gpui_kit::component::{
    WindowExt,
    input::{Input, InputEvent, InputState},
};
use ylmcl_contract::{DownloadRecipe, UrlDownloadRequest};
struct Form {
    owner: WeakEntity<Transfers>,
    url: Entity<InputState>,
    dir: Entity<InputState>,
    sha: Entity<InputState>,
    extra: crate::disclosure::Disclosure,
    busy: bool,
    error: Option<String>,
    _events: Vec<Subscription>,
}
impl Transfers {
    pub(super) fn link(&self, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let f = cx.new(|cx| {
            let url = cx.new(|cx| InputState::new(w, cx).placeholder("https://…"));
            let dir = cx.new(|cx| InputState::new(w, cx).placeholder("选择保存文件夹"));
            let sha = cx.new(|cx| InputState::new(w, cx).placeholder("40 位十六进制字符"));
            let events = [&url, &dir, &sha].map(|f| {
                cx.subscribe(f, |_, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify()
                    }
                })
            });
            Form {
                owner,
                url,
                dir,
                sha,
                extra: Default::default(),
                busy: false,
                error: None,
                _events: events.into(),
            }
        });
        w.open_dialog(cx, move |d, _, cx| {
            let free = !f.read(cx).busy;
            d.centered()
                .entrance(component::dialog::DialogEntrance::FadeSlide)
                .w(px(555.))
                .title("从链接下载")
                .keyboard(free)
                .overlay_closable(free)
                .close_button(free)
                .child(f.clone())
        })
    }
}
impl Form {
    fn submit(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(o) = self.owner.upgrade() else {
            return;
        };
        let addr = self.url.read(cx).value().trim().to_owned();
        let folder = self.dir.read(cx).value().trim().to_owned();
        let sha = self.sha.read(cx).value().trim().to_owned();
        if addr.is_empty() || folder.is_empty() {
            return;
        }
        if !sha.is_empty() && (sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit())) {
            self.error = Some("SHA-1 需要完整的 40 位十六进制字符。".into());
            cx.notify();
            return;
        }
        let req = UrlDownloadRequest {
            url: Some(addr),
            directory: folder.into(),
            sha1: (!sha.is_empty()).then_some(sha),
        };
        let svc = o.read(cx).service.clone();
        let j = o.read(cx).runtime.spawn_blocking(move || {
            svc.start_download(DownloadRecipe::Url(req))
                .map(|t| t.task_id)
                .map_err(|e| e.message)
        });
        let win = w.window_handle();
        self.busy = true;
        self.error = None;
        cx.spawn(async move |v, cx| {
            let r = j.await.map_err(|e| e.to_string()).and_then(|r| r);
            match r {
                Ok(id) => {
                    let _ = win.update(cx, |_, w, cx| {
                        super::clear_download_notice(w, cx);
                        w.close_dialog(cx);
                    });
                    o.update(cx, |s, cx| s.open(Some(id), cx));
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify()
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
}
impl Render for Form {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy;
        let mut d=crate::ui::column().child(crate::ui::note("支持文件直链和 Modrinth、CurseForge、Hangar 文件页。下载后只保存文件，由你决定是否导入。",cx)).child(div().font_weight(FontWeight::SEMIBOLD).child("下载地址")).child(Input::new(&self.url).aria_label("下载地址").disabled(busy)).child(div().font_weight(FontWeight::SEMIBOLD).child("保存文件夹")).child(div().flex().gap_2().child(div().flex_1().child(Input::new(&self.dir).aria_label("保存文件夹").disabled(busy))).child(Button::new("link-folder").outline().label("浏览").accessibility_label("选择保存文件夹").disabled(busy).on_click(cx.listener(|_,_,w,cx|{
    let win=w.window_handle();let prompt=cx.prompt_for_paths(PathPromptOptions{files:false,directories:true,multiple:false,prompt:Some("选择保存文件夹".into())});cx.spawn(async move|v,cx|{let r=prompt.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.to_string()));let _=win.update(cx,|_,w,cx|v.update(cx,|s,cx|{match r{Ok(Some(paths))=>if let Some(p)=paths.first(){s.dir.update(cx,|i,cx|i.set_value(p.to_string_lossy().into_owned(),w,cx))},Ok(None)=>{},Err(e)=>s.error=Some(e)}cx.notify()}));}).detach()
 }))))
 .child(self.extra.button("link-checksum","核对文件完整性（可选）",w,cx).tooltip("用发布者提供的校验值判断下载内容是否一致。校验一致不能保证文件安全。").on_click(cx.listener(|s,_,_,cx|{s.extra.toggle(cx.reduce_motion());cx.notify()})));
        if self.extra.open() {
            d = d.child("来源公布的 SHA-1").child(
                Input::new(&self.sha)
                    .aria_label("来源公布的 SHA-1")
                    .disabled(busy),
            )
        }
        d.children(
            self.error
                .clone()
                .map(|e| div().text_color(cx.theme().danger).child(e)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("link-cancel")
                        .outline()
                        .label("取消")
                        .disabled(busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("link-submit")
                        .primary()
                        .label("开始下载")
                        .disabled(
                            busy || self.url.read(cx).value().trim().is_empty()
                                || self.dir.read(cx).value().trim().is_empty(),
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.submit(w, cx))),
                ),
        )
    }
}
