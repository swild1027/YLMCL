//! The active account, a temporary fitting, and the recipient are independent.
//! No catalogue I/O runs during ordinary play or pointer motion.
use super::{Portrait, Skin, retire_image};
use crate::{
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
    ui,
};
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::{
    AppService,
    wardrobe::{Assignment, PAGE, Provider, Recipient, SavedSkin},
};
use ylmcl_contract::{AppearanceSnapshot, AppearanceSource, AppearanceTarget, SkinModel};

mod view;
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

struct Card {
    asset: SavedSkin,
    look: Arc<Skin>,
}
pub(super) struct Book {
    fallback: AppearanceTarget,
    picker: Picker,
    _selection: Subscription,
    people: Vec<Recipient>,
    person: Option<usize>,
    labels: Vec<Choice>,
    offset: usize,
    total: usize,
    skipped: usize,
    cards: Vec<Card>,
    chosen: Option<usize>,
    input: Entity<InputState>,
    draft: Option<Arc<Skin>>,
    current: bool,
    loading: bool,
    writing: bool,
    reading: bool,
    turn: u64,
    result: Option<Result<String, String>>,
    window: AnyWindowHandle,
}
impl Book {
    fn take_faces(&mut self, cx: &mut App) {
        for card in self.cards.drain(..) {
            retire_image(card.look.face.clone(), cx)
        }
        self.chosen = None;
    }
    fn discard_draft(&mut self, _cx: &mut App) {
        self.draft = None;
    }
    fn fit_recipient(&mut self) {
        let Some(name) = self.recipient().map(|p| p.name.clone()) else {
            return;
        };
        if let Some(ix) = self.chosen
            && let Some(card) = self.cards.get_mut(ix)
            && card.look.name != name
        {
            // Change only the preview nametag. A live account never switches.
            let mut skin = (*card.look).clone();
            skin.name = name;
            card.look = Arc::new(skin);
        }
    }
    fn recipient(&self) -> Option<&Recipient> {
        self.person.and_then(|i| self.people.get(i))
    }
    fn selected(&self) -> Option<&Card> {
        self.chosen.and_then(|i| self.cards.get(i))
    }
    fn sync(&self, w: &mut Window, cx: &mut App) {
        let selected = self.person.map(|i| i.to_string());
        picker::sync(&self.picker, self.labels.clone(), selected.as_ref(), w, cx);
    }
    fn set_people(
        &mut self,
        mut people: Vec<Recipient>,
        target: Option<&AppearanceTarget>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let last = self.recipient().map(|p| p.target.clone());
        let desired = last.as_ref().or(target);
        people.sort_by_key(|p| Some(&p.target) != target);
        self.person = people.iter().position(|p| Some(&p.target) == desired);
        self.labels = people
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let service = match (&p.target, p.provider()) {
                    (AppearanceTarget::Account(_), Provider::Local) => "离线账号",
                    (AppearanceTarget::Instance(_), _) => "游戏离线身份",
                    (_, Provider::Local) => "本机离线身份",
                    (_, Provider::Minecraft) => "Minecraft 官网",
                    (_, Provider::LittleSkin) => "LittleSkin",
                };
                let title = format!("{} · {service}", p.name);
                let title = if people
                    .iter()
                    .filter(|r| r.name == p.name && r.provider() == p.provider())
                    .take(2)
                    .count()
                    > 1
                {
                    format!("{title} · {}", i + 1)
                } else {
                    title
                };
                Choice::new(
                    i.to_string(),
                    title,
                    if Some(&p.target) == target {
                        "当前角色"
                    } else {
                        ""
                    },
                )
            })
            .collect();
        self.people = people;
        self.sync(w, cx)
    }
}

fn preview(bytes: &[u8], name: String, model: SkinModel) -> Result<Arc<Skin>, String> {
    Skin::from_snapshot(AppearanceSnapshot {
        target: AppearanceTarget::Offline,
        display_name: name,
        default_uuid: None,
        model,
        source: AppearanceSource::Local,
        png: Some(bytes.to_owned()),
    })
    .map(Arc::new)
}

impl Portrait {
    pub(crate) fn changing_skin(&self) -> bool {
        self.saving || self.collection.as_ref().is_some_and(|c| c.writing)
    }
    pub(super) fn try_on(&self) -> Option<&Arc<Skin>> {
        let book = self
            .collection
            .as_ref()
            .filter(|b| self.wardrobe && !b.current)?;
        book.draft
            .as_ref()
            .or_else(|| book.selected().map(|c| &c.look))
    }
    pub(super) fn shown_skin(&self) -> Option<&Arc<Skin>> {
        self.try_on().or(self.skin.as_ref())
    }

    pub(super) fn open_collection(
        &mut self,
        fallback: AppearanceTarget,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_collection(cx);
        let targets = picker::new(w, cx);
        let selection = cx.subscribe(&targets, |s, _, Confirm(value): &Confirm, cx| {
            let Some(book) = s.collection.as_mut().filter(|b| !b.writing && !b.reading) else {
                return;
            };
            book.person = value
                .parse::<usize>()
                .ok()
                .filter(|i| *i < book.people.len());
            book.result = None;
            book.fit_recipient();
            s.switch_camera(cx)
        });
        self.collection = Some(Book {
            fallback,
            picker: targets,
            _selection: selection,
            people: vec![],
            person: None,
            labels: vec![],
            offset: 0,
            total: 0,
            skipped: 0,
            cards: vec![],
            chosen: None,
            input: cx.new(|cx| InputState::new(w, cx).placeholder("为这张皮肤起个名字")),
            draft: None,
            current: false,
            loading: false,
            writing: false,
            reading: false,
            turn: 0,
            result: None,
            window: w.window_handle(),
        });
        self.load_collection(0, None, cx)
    }
    pub(super) fn close_collection(&mut self, cx: &mut Context<Self>) {
        self.collection_epoch = self.collection_epoch.wrapping_add(1);
        if let Some(mut b) = self.collection.take() {
            b.take_faces(cx);
            b.discard_draft(cx)
        }
    }
    pub(super) fn show_current(&mut self, cx: &mut Context<Self>) {
        if let Some(book) = &mut self.collection {
            book.current = true;
            book.chosen = None;
            book.discard_draft(cx);
        }
        self.switch_camera(cx)
    }
    fn load_collection(
        &mut self,
        offset: usize,
        select: Option<SavedSkin>,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.collection.as_mut() else {
            return;
        };
        book.turn += 1;
        let turn = book.turn;
        let epoch = self.collection_epoch;
        let fallback = book.fallback.clone();
        let window = book.window;
        book.loading = true;
        if select.is_none() {
            book.result = None
        }
        let svc = self.service.clone();
        let model_name = self
            .skin
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or("Player".into());
        let task = self.runtime.spawn_blocking(move || {
            let people = svc
                .wardrobe_recipients(Some(&fallback))
                .map_err(|e| e.message);
            let page = svc.saved_skins(offset).map_err(|e| e.message).map(|page| {
                let mut failed = page.unreadable;
                let cards = page
                    .items
                    .into_iter()
                    .filter_map(|asset| {
                        match preview(&asset.bytes, model_name.clone(), asset.model) {
                            Ok(mut look) => {
                                Arc::make_mut(&mut look).encoded = asset.bytes.clone();
                                Some(Card { asset, look })
                            }
                            Err(_) => {
                                failed += 1;
                                None
                            }
                        }
                    })
                    .collect::<Vec<_>>();
                (cards, page.total, page.offset, failed)
            });
            (people, page)
        });
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string());
            let _ = window.update(cx, |_, w, cx| {
                let _ = v.update(cx, |s, cx| {
                    if s.collection_epoch != epoch {
                        return;
                    }
                    let Some(book) = s.collection.as_mut().filter(|b| turn == b.turn) else {
                        return;
                    };
                    book.loading = false;
                    match result {
                        Err(e) => book.result = Some(Err(e)),
                        Ok((people, page)) => {
                            match people {
                                Ok(rows) => book.set_people(rows, s.target.as_ref(), w, cx),
                                Err(e) => {
                                    book.set_people(vec![], None, w, cx);
                                    book.result = Some(Err(e))
                                }
                            }
                            match page {
                                Ok((cards, total, from, failed)) => {
                                    book.take_faces(cx);
                                    book.cards = cards;
                                    book.total = total;
                                    book.offset = from;
                                    book.skipped = failed;
                                    book.chosen = select.as_ref().and_then(|key| {
                                        book.cards.iter().position(|c| c.asset.same_entry(key))
                                    });
                                    book.fit_recipient();
                                }
                                Err(e) => book.result = Some(Err(e)),
                            }
                        }
                    }
                    s.switch_camera(cx)
                });
            });
        })
        .detach();
        cx.notify()
    }

    fn choose_collection_png(&mut self, cx: &mut Context<Self>) {
        if self.picker_open || self.changing_skin() {
            return;
        }
        let epoch = self.collection_epoch;
        self.picker_open = true;
        let request = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要收藏的皮肤 PNG".into()),
        });
        cx.spawn(async move |v, cx| {
            let result = request
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = v.update(cx, |s, cx| {
                s.picker_open = false;
                if s.collection_epoch != epoch {
                    return;
                }
                match result {
                    Ok(Some(paths)) => {
                        if let Some(file) = paths.into_iter().next() {
                            s.import_to_collection(file, cx)
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        if let Some(b) = &mut s.collection {
                            b.result = Some(Err(e))
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    pub(crate) fn import_to_collection(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(b) = self
            .collection
            .as_mut()
            .filter(|b| !b.writing && !b.reading && b.draft.is_none())
        else {
            return;
        };
        b.current = false;
        b.reading = true;
        b.result = None;
        let epoch = self.collection_epoch;
        let window = b.window;
        let name = self
            .skin
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or("Player".into());
        let task = self.runtime.spawn_blocking(move || {
            let (label, model, bytes) = AppService::skin_draft(&path).map_err(|e| e.message)?;
            preview(&bytes, name, model).map(|look| (label, look))
        });
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = window.update(cx, |_, w, cx| {
                let _ = v.update(cx, |s, cx| {
                    if epoch != s.collection_epoch {
                        return;
                    }
                    let Some(book) = s.collection.as_mut() else {
                        return;
                    };
                    book.reading = false;
                    match result {
                        Ok((label, draft)) => {
                            book.draft = Some(draft);
                            book.chosen = None;
                            book.input.update(cx, |i, cx| i.set_value(label, w, cx));
                        }
                        Err(e) => book.result = Some(Err(e)),
                    }
                    s.switch_camera(cx)
                });
            });
        })
        .detach();
        cx.notify()
    }

    fn draft_current(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &self.skin else { return };
        let Some(book) = self
            .collection
            .as_mut()
            .filter(|b| !b.reading && !b.writing)
        else {
            return;
        };
        book.input.update(cx, |i, cx| {
            i.set_value(format!("{} 的皮肤", active.name), w, cx)
        });
        // The shared pixels remain immutable. Changing the model clones only the draft.
        book.draft = Some(active.clone());
        book.chosen = None;
        book.current = false;
        book.result = None;
        self.switch_camera(cx)
    }
    fn save_draft_skin(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.collection.as_mut().filter(|b| !b.writing) else {
            return;
        };
        let Some(draft) = &book.draft else { return };
        let label = book.input.read(cx).value().trim().to_owned();
        let bytes = draft.encoded.clone();
        let model = if draft.slim {
            SkinModel::Slim
        } else {
            SkinModel::Classic
        };
        let epoch = self.collection_epoch;
        let svc = self.service.clone();
        book.writing = true;
        book.result = None;
        let task = self
            .runtime
            .spawn_blocking(move || svc.save_skin(&label, model, &bytes).map_err(|e| e.message));
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if epoch != s.collection_epoch {
                    return;
                }
                let Some(b) = s.collection.as_mut() else {
                    return;
                };
                b.writing = false;
                match result {
                    Ok(saved) => {
                        b.result = Some(Ok(format!(
                            "「{}」已收藏。可以为不同账号选用。",
                            saved.name
                        )));
                        b.discard_draft(cx);
                        s.load_collection(0, Some(saved), cx);
                    }
                    Err(e) => b.result = Some(Err(e)),
                }
                s.switch_camera(cx)
            });
        })
        .detach();
        cx.notify()
    }

    fn use_saved_skin(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self
            .collection
            .as_mut()
            .filter(|b| !b.writing && !b.loading)
        else {
            return;
        };
        let (Some(card), Some(person)) = (book.selected(), book.recipient()) else {
            return;
        };
        let asset = card.asset.clone();
        let who = person.clone();
        let epoch = self.collection_epoch;
        book.writing = true;
        book.result = None;
        let data = self.data.clone();
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            let outcome = svc.assign_saved_skin(&asset, &who).map_err(|e| e.message)?;
            let preview = super::preferences::enabled(&data, &who.target).ok();
            Ok::<_, String>((outcome, who, preview))
        });
        cx.spawn(async move|v,cx|{
            let result=task.await.map_err(|e|e.to_string()).and_then(|r|r);
            let _=v.update(cx,|s,cx|{
                if epoch!=s.collection_epoch{return}
                let Some(b)=s.collection.as_mut()else{return};
                b.writing=false;
                match result{
                    Err(e)=>b.result=Some(Err(e)),
                    Ok((Assignment::Local,who,preview))=>{
                        let same=b.people.iter().any(|p|Some(&p.target)==s.target.as_ref()&&p.same_player(&who));
                        let hint=match preview{Some(true)=>"此角色仍在使用单独的预览。",None=>"未能读取预览偏好。",Some(false)=>"没有更改启动账号。"};
                        b.result=Some(Ok(format!("已为 {} 设置离线皮肤。{hint}",who.name)));
                        if same{s.read_skin(cx)}
                    }
                    Ok((Assignment::Website{png,url},who,_))=>{
                        let Some(path)=png.to_str()else{b.result=Some(Err("路径无法复制，请用「定位 PNG」手动选择。".into()));cx.notify();return};
                        #[cfg(windows)]
                        let path=if let Some(unc)=path.strip_prefix(r"\\?\UNC\"){format!(r"\\{unc}")}else{path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()};
                        cx.write_to_clipboard(ClipboardItem::new_string(path.to_owned()));
                        cx.open_url(url);
                        b.result=Some(Ok(format!("已准备好 PNG。登录网站核对角色 {}，在文件选择框中按 Ctrl+V 粘贴路径，再确认上传。",who.name)));
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify()
    }
    fn locate_collection(&mut self, selected: bool, cx: &mut Context<Self>) {
        let Some(book) = self.collection.as_ref() else {
            return;
        };
        let asset = book
            .selected()
            .map(|c| c.asset.clone())
            .filter(|_| selected);
        if selected && asset.is_none() {
            return;
        }
        let epoch = self.collection_epoch;
        let svc = self.service.clone();
        let task = self.runtime.spawn_blocking(move || {
            match asset {
                Some(card) => svc.saved_skin_file(&card),
                None => svc.wardrobe_directory(),
            }
            .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.collection_epoch != epoch {
                    return;
                }
                match result {
                    Ok(p) => {
                        if selected {
                            cx.reveal_path(&p)
                        } else {
                            cx.open_with_system(&p)
                        }
                    }
                    Err(e) => {
                        if let Some(b) = &mut s.collection {
                            b.result = Some(Err(e));
                            cx.notify()
                        }
                    }
                }
            });
        })
        .detach()
    }
}
