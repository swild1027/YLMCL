//! The player shell owns chrome prefs and one small title texture. Neither
//! the server console nor the navigation routes are controlled by visibility.
pub(crate) mod store;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    file_work::FileWork,
    home_scene::{HomeScene, TitleArt},
    picker::{self, Choice, Confirm, Picker},
};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::{path::PathBuf, sync::Arc};
pub(crate) use store::Nav;
use store::{Align, Config};

struct Form {
    title: Entity<InputState>,
    choices: Picker,
    window: AnyWindowHandle,
    _subscriptions: [Subscription; 2],
}

pub(crate) struct Applied;
impl EventEmitter<Applied> for Panel {}

pub(crate) struct Panel {
    data: PathBuf,
    files: FileWork,
    home: Entity<HomeScene>,
    _gallery: Subscription,
    config: Option<Config>,
    draft: Config,
    form: Option<Form>,
    busy: bool,
    expanded: bool,
    error: Option<String>,
    saved: bool,
    picture: Option<TitleArt>,
    art: Option<Arc<RenderImage>>,
    art_error: bool,
    art_revision: u64,
}

impl Panel {
    pub(crate) fn new(
        data: PathBuf,
        files: FileWork,
        home: Entity<HomeScene>,
        cx: &mut Context<Self>,
    ) -> Self {
        let gallery = cx.observe(&home, |s: &mut Self, _, cx| {
            s.sync_choices(cx);
            s.refresh_art(cx);
        });
        Self {
            data,
            files,
            home,
            _gallery: gallery,
            config: None,
            draft: Config::default(),
            form: None,
            busy: false,
            expanded: false,
            error: None,
            saved: false,
            picture: None,
            art: None,
            art_error: false,
            art_revision: 0,
        }
    }

    pub(crate) fn title(&self) -> &str {
        self.config.as_ref().map_or("", |c| &c.title)
    }
    pub(crate) fn centered(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.align == Align::Center)
    }
    pub(crate) fn image(&self) -> Option<&Arc<RenderImage>> {
        self.art.as_ref()
    }
    pub(crate) fn hidden(&self, item: Nav) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.hidden.contains(&item))
    }
    pub(crate) fn hidden_count(&self) -> usize {
        self.config.as_ref().map_or(0, |c| c.hidden.len())
    }

    pub(crate) fn load_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.config.is_none() && self.error.is_none() {
            self.load(cx);
        }
    }

    pub(crate) fn prepare(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .form
            .as_ref()
            .is_some_and(|f| f.window == w.window_handle())
        {
            return;
        }
        let draft_title = self
            .form
            .as_ref()
            .map(|form| form.title.read(cx).value().to_string())
            .unwrap_or_else(|| self.draft.title.clone());
        let title = cx.new(|cx| InputState::new(w, cx).placeholder("可选，如「我的冒险」"));
        title.update(cx, |i, cx| i.set_value(draft_title, w, cx));
        let choices = picker::new(w, cx);
        let subscriptions = [
            cx.subscribe(&title, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&choices, |s, _, Confirm(id), cx| {
                s.draft.image = (!id.is_empty()).then(|| id.clone());
                cx.notify();
            }),
        ];
        self.form = Some(Form {
            title,
            choices,
            window: w.window_handle(),
            _subscriptions: subscriptions,
        });
        self.sync_choices(cx);
        self.load_if_needed(cx);
    }

    fn sync_choices(&self, cx: &mut Context<Self>) {
        let Some(form) = &self.form else { return };
        let mut rows = vec![Choice::new("", "不显示", "")];
        rows.extend(self.home.read(cx).title_choices());
        let selected = self.draft.image.clone().unwrap_or_default();
        if !selected.is_empty() && !rows.iter().any(|row| row.value == selected) {
            rows.push(Choice::new(
                &selected,
                "图片不在图库",
                "请选择替换项或不显示",
            ));
        }
        let w = form.window;
        let picker = form.choices.clone();
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, w, cx| {
                picker::sync(&picker, rows, Some(&selected), w, cx)
            });
        });
    }

    fn refresh_art(&mut self, cx: &mut Context<Self>) {
        let selected = self.config.as_ref().and_then(|c| c.image.as_deref());
        let source = selected.and_then(|id| self.home.read(cx).title_art(id));
        let missing =
            selected.is_some() && source.is_none() && self.home.read(cx).title_library_loaded();
        if source == self.picture {
            if source.is_none() && self.art_error != missing {
                self.art_error = missing;
                cx.notify();
            }
            return;
        }
        self.picture = source.clone();
        self.art_error = missing;
        self.art_revision += 1;
        if let Some(retired) = self.art.take() {
            cx.defer(move |cx| cx.drop_image(retired, None));
            cx.emit(Applied);
        }
        if let Some(source) = source {
            let revision = self.art_revision;
            let task = self.files.run(move || source.thumbnail());
            cx.spawn(async move |view, cx| {
                let result = task.await.and_then(|r| r);
                let _ = view.update(cx, |s, cx| {
                    if s.art_revision != revision {
                        return;
                    }
                    match result {
                        Ok(image) => {
                            s.art = Some(image);
                            cx.emit(Applied);
                        }
                        Err(_) => s.art_error = true,
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn sync_draft(&mut self, cx: &mut Context<Self>) {
        self.draft = self.config.clone().unwrap_or_default();
        if let Some(form) = &self.form {
            let window = form.window;
            let input = form.title.clone();
            let text = self.draft.title.clone();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    input.update(cx, |i, cx| i.set_value(text, w, cx))
                });
            });
            self.sync_choices(cx);
        }
    }

    fn install(&mut self, config: Config, cx: &mut Context<Self>) {
        let changed = self.config.as_ref() != Some(&config);
        let wants_art = config.image.is_some();
        self.config = Some(config);
        self.sync_draft(cx);
        if wants_art {
            self.home.update(cx, |scene, cx| scene.ensure_loaded(cx));
        }
        self.refresh_art(cx);
        if changed {
            cx.emit(Applied);
        }
    }

    pub(crate) fn backup_busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn reload_after_backup(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.saved = false;
        let data = self.data.clone();
        let task = self.files.run(move || store::load(&data));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(config) => s.install(config, cx),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn current_draft(&self, cx: &App) -> Config {
        let mut draft = self.draft.clone();
        if let Some(form) = &self.form {
            draft.title = form.title.read(cx).value().trim().to_owned();
        }
        draft
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(expected) = self.config.clone() else {
            return;
        };
        let draft = self.current_draft(cx);
        if draft == expected {
            return;
        }
        self.busy = true;
        self.saved = false;
        self.error = None;
        let data = self.data.clone();
        let task = self.files.run(move || {
            store::save(&data, &expected, &draft)?;
            Ok::<_, String>(draft)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(config) => {
                        s.install(config, cx);
                        s.saved = true;
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
