//! The player shell owns the applied scene. A framing dialog owns only a
//! draft; browsing/decoding media is not permission to change the homepage.
mod editor;
pub(crate) mod storage;
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

use crate::{
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariant, ButtonVariants},
        checkbox::Checkbox,
        dialog::DialogEntrance,
        radio::{Radio, RadioGroup},
    },
    *,
};
use std::{path::PathBuf, sync::Arc};
use storage::{Config, Mode, Photo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Daybreak,
    Valley,
    BlueCamp,
}

impl Preset {
    pub(crate) const BLUE_CAMP_ID: &str = "blue-camp";

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            Self::BLUE_CAMP_ID => Some(Self::BlueCamp),
            "ylmcl-valley" => Some(Self::Valley),
            "ylmcl-daybreak" => Some(Self::Daybreak),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::BlueCamp => Self::BLUE_CAMP_ID,
            Self::Valley => "ylmcl-valley",
            Self::Daybreak => "ylmcl-daybreak",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::BlueCamp => "蓝夜营地",
            Self::Valley => "松林夕照",
            Self::Daybreak => "晨曦瞭望塔",
        }
    }

    fn landscape(classic: bool) -> Self {
        if classic {
            Self::Valley
        } else {
            Self::Daybreak
        }
    }
    fn webp(self) -> Option<&'static [u8]> {
        match self {
            Self::Daybreak => Some(include_bytes!("../assets/daybreak.webp")),
            Self::Valley => Some(include_bytes!(
                "../../frontend/src/assets/taiga-valley.webp"
            )),
            Self::BlueCamp => None,
        }
    }
    fn framing(self) -> Framing {
        match self {
            Self::Daybreak | Self::Valley => Framing {
                fit: Fit::Cover,
                x: 50,
                y: 50,
                dim: 0,
                blur: 0,
            },
            Self::BlueCamp => Framing {
                fit: Fit::Cover,
                x: 60,
                y: 58,
                dim: 8,
                blur: 0,
            },
        }
    }
}

/// Prepared pixels and original bytes; not a library asset until Apply succeeds.
pub(crate) struct MomentFraming(Applied);

impl MomentFraming {
    pub(crate) fn prepare(name: String, bytes: Vec<u8>) -> Result<Self, String> {
        storage::import_bytes(name, bytes).map(|photo| Self(photo.framed(Framing::default())))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fit {
    Cover,
    Contain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Framing {
    pub(crate) fit: Fit,
    pub(crate) x: u8,
    pub(crate) y: u8,
    pub(crate) dim: u8,
    pub(crate) blur: u8,
}

impl Default for Framing {
    fn default() -> Self {
        Self {
            fit: Fit::Cover,
            x: 50,
            y: 60,
            dim: 24,
            blur: 0,
        }
    }
}

impl Framing {
    pub(crate) fn valid(self) -> bool {
        self.x <= 100 && self.y <= 100 && self.dim <= 85 && self.blur <= 16
    }
}

#[derive(Clone)]
struct Applied {
    photo: Photo,
    image: Arc<RenderImage>,
}
impl Applied {
    fn from_photo(photo: Photo, framing: Framing) -> Self {
        let image = photo.render(framing.blur);
        Self { photo, image }
    }
}

fn pinned(data: &std::path::Path, config: &Config) -> Result<Option<Applied>, String> {
    if config.mode() != Mode::Custom {
        return Ok(None);
    }
    if let Some(preset) = config.active.as_deref().and_then(Preset::from_id) {
        return storage::open_preset(preset).map(|photo| Some(photo.framed(config.framing)));
    }
    config
        .selected()
        .map(|asset| {
            storage::open(data, asset).map(|photo| Applied::from_photo(photo, config.framing))
        })
        .transpose()
}

fn next_picture(
    data: &std::path::Path,
    config: &Config,
    displayed: Option<&str>,
    cached: Option<Applied>,
) -> Result<Option<Applied>, String> {
    if config.assets.is_empty() {
        return pinned(data, config);
    }
    let current = displayed.or(config.active.as_deref());
    let start = current
        .and_then(|id| config.assets.iter().position(|a| a.id == id))
        .map_or(0, |i| i + 1);
    for asset in config
        .assets
        .iter()
        .cycle()
        .skip(start)
        .take(config.assets.len())
    {
        if cached
            .as_ref()
            .is_some_and(|a| a.photo.picture.asset() == Some(asset))
            && storage::is_present(data, asset)
        {
            return Ok(cached);
        }
        if let Ok(photo) = storage::open(data, asset) {
            return Ok(Some(Applied::from_photo(photo, config.framing)));
        }
    }
    Err("轮换图库没有可读的图片。请重新关联或导入图片。".into())
}

enum Choose {
    Frame,
    Files,
    Folder,
    Relink(storage::Asset),
}

enum LibraryChange {
    Relink(storage::Asset, PathBuf),
    Remove(storage::Asset),
    Rotate(bool),
}
impl Applied {
    fn uses(&self, image: &Arc<RenderImage>) -> bool {
        Arc::ptr_eq(&self.image, image) || Arc::ptr_eq(&self.photo.render(0), image)
    }
}

#[derive(Clone)]
struct Sample {
    title: String,
    detail: String,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            title: "从第一个世界开始".into(),
            detail: "选择 Minecraft 版本，或导入已有整合包。".into(),
        }
    }
}

fn sample_card(art: impl IntoElement, sample: &Sample, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
        .child(art)
        .child(
            div()
                .px_4()
                .py_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(sample.title.clone()),
                )
                .child(crate::settings::muted(sample.detail.clone(), cx)),
        )
}

pub(crate) struct HomeScene {
    data: PathBuf,
    files: FileWork,
    config: Option<Config>,
    active: Option<Applied>,
    notice: Option<Result<&'static str, String>>,
    working: bool,
    library: Option<(AnyWindowHandle, Picker, Subscription)>,
    library_target: Option<String>,
    at_home: bool,
    pending_visit: bool,
    valley: Option<Arc<Image>>,
    preview: crate::art::SkyPreview,
    classic: bool,
    sample: Sample,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TitleArt {
    root: PathBuf,
    asset: storage::Asset,
}

impl TitleArt {
    pub(crate) fn thumbnail(&self) -> Result<Arc<RenderImage>, String> {
        storage::title_thumbnail(&self.root, &self.asset)
    }
}

pub(crate) struct Imported {
    config: Config,
    image: Result<Option<Applied>, String>,
    count: usize,
    scene: bool,
}

impl Imported {
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    pub(crate) fn applied_scene(&self) -> bool {
        self.scene
    }
}

impl HomeScene {
    pub(crate) fn title_choices(&self) -> impl Iterator<Item = Choice> + '_ {
        self.config
            .iter()
            .flat_map(|c| &c.assets)
            .map(|asset| Choice::new(&asset.id, &asset.name, ""))
    }

    pub(crate) fn title_library_loaded(&self) -> bool {
        self.config.is_some()
    }

    pub(crate) fn title_art(&self, id: &str) -> Option<TitleArt> {
        let asset = self
            .config
            .as_ref()?
            .assets
            .iter()
            .find(|asset| asset.id == id)?
            .clone();
        Some(TitleArt {
            root: self.data.clone(),
            asset,
        })
    }

    pub(crate) fn new(data: PathBuf, files: FileWork) -> Self {
        Self {
            data,
            files,
            config: None,
            active: None,
            notice: None,
            working: false,
            library: None,
            library_target: None,
            at_home: false,
            pending_visit: false,
            valley: None,
            preview: Default::default(),
            classic: false,
            sample: Sample::default(),
        }
    }

    pub(crate) fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.config.is_none() && self.notice.is_none() {
            self.load(cx);
        }
    }

    pub(crate) fn can_migrate(&self) -> bool {
        !self.working
    }

    pub(crate) fn begin_migration(&mut self, cx: &mut Context<Self>) {
        self.working = true;
        cx.notify();
    }

    pub(crate) fn reload_after_backup(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    pub(crate) fn migrate(
        data: &std::path::Path,
        file: &mut std::fs::File,
        bundle: &crate::legacy_media::Bundle,
        use_scene: bool,
    ) -> Result<Imported, String> {
        let (config, count, scene) = storage::migrate(data, file, bundle, use_scene)?;
        let image = pinned(data, &config);
        Ok(Imported {
            config,
            image,
            count,
            scene,
        })
    }

    pub(crate) fn finish_migration(&mut self, imported: Option<Imported>, cx: &mut Context<Self>) {
        if let Some(Imported {
            config,
            image,
            scene,
            ..
        }) = imported
        {
            match image {
                Ok(image) => {
                    // A library-only import must not restart a rotation or
                    // replace the picture already displayed at the homepage.
                    let applied = if scene {
                        image
                    } else {
                        self.active.clone().or(image)
                    };
                    self.install(config, applied, None, cx);
                }
                Err(e) => self.install(config, None, Some(Err(e)), cx),
            }
        }
        self.settle(cx);
    }

    pub(crate) fn set_home_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.at_home == visible {
            return;
        }
        self.at_home = visible;
        self.pending_visit = visible;
        self.advance_home_visit(cx);
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.working = false;
        self.advance_home_visit(cx);
        cx.notify();
    }

    fn advance_home_visit(&mut self, cx: &mut Context<Self>) {
        if self.working || !self.pending_visit {
            return;
        }
        let Some(config) = self.config.clone() else {
            if self.notice.is_none() {
                self.load(cx);
            } else {
                self.pending_visit = false;
            }
            return;
        };
        self.pending_visit = false;
        if !config.rotates_on_visit() {
            return;
        }
        self.working = true;
        let data = self.data.clone();
        let active = self.active.clone();
        let actual = self.displayed_id().map(str::to_owned);
        let job = self
            .files
            .run(move || next_picture(&data, &config, actual.as_deref(), active));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.at_home
                    && !s.pending_visit
                    && let Some(config) = s.config.clone()
                {
                    match result {
                        Ok(image) => s.install(config, image, None, cx),
                        Err(e) => s.install(config, None, Some(Err(e)), cx),
                    }
                }
                s.settle(cx);
            });
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let should_rotate = self.at_home && std::mem::take(&mut self.pending_visit);
        let actual = self.displayed_id().map(str::to_owned);
        let data = self.data.clone();
        let job = self.files.run(move || {
            let config = storage::read(&data)?;
            let applied = if should_rotate && config.rotates_on_visit() {
                next_picture(&data, &config, actual.as_deref(), None)
            } else {
                pinned(&data, &config)
            };
            Ok::<_, String>((config, applied))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok((config, applied)) => {
                        let (image, notice) = match applied {
                            Ok(image) => (image, None),
                            Err(e) => (None, Some(Err(format!("当前图片不可用，已显示山谷。{e}")))),
                        };
                        s.install(config, image, notice, cx);
                    }
                    Err(e) => {
                        if s.config.is_none() {
                            s.prepare_valley(cx);
                        }
                        s.notice = Some(Err(e));
                    }
                }
                s.settle(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn install(
        &mut self,
        config: Config,
        image: Option<Applied>,
        notice: Option<Result<&'static str, String>>,
        cx: &mut Context<Self>,
    ) {
        let mode = config.mode();
        let image = if mode == Mode::Custom { image } else { None };
        if let Some(old) = self.active.take() {
            let original = old.photo.render(0);
            let distinct = !Arc::ptr_eq(&original, &old.image);
            let kept = image.as_ref().is_some_and(|new| new.uses(&old.image));
            let kept_original = image.as_ref().is_some_and(|new| new.uses(&original));
            cx.defer(move |cx| {
                if !kept {
                    cx.drop_image(old.image, None);
                }
                if distinct && !kept_original {
                    cx.drop_image(original, None);
                }
            });
        }
        self.active = image;
        if mode == Mode::Off || self.active.is_some() {
            self.retire_valley(cx);
        } else {
            self.prepare_valley(cx);
        }
        self.config = Some(config);
        self.notice = notice;
        cx.notify();
    }

    fn prepare_valley(&mut self, cx: &mut App) {
        self.classic = cx.try_global::<crate::preferences::Preferences>().is_some_and(|p| p.classic_valley);
        let valley = self.valley.get_or_insert_with(|| {
            let bytes = Preset::landscape(self.classic)
                .webp()
                .expect("bundled landscape");
            Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec()))
        });
        if self.at_home { valley.prime_decode(cx); }
    }

    pub(crate) fn refresh_default(&mut self, cx: &mut Context<Self>) {
        if self.valley.is_some() && self.classic != cx.global::<crate::preferences::Preferences>().classic_valley {
            self.retire_valley(cx);
            self.prepare_valley(cx);
            cx.notify();
        }
    }

    fn retire_valley(&mut self, cx: &mut Context<Self>) {
        let Some(valley) = self.valley.take() else {
            return;
        };
        let preview = std::mem::take(&mut self.preview);
        cx.defer(move |cx| {
            valley.evict_decoded(cx);
            if let Some(frame) = preview.get() { cx.drop_image(frame.clone(), None); }
        });
    }

    pub(crate) fn has_backdrop(&self) -> bool {
        self.active.is_some() || self.valley.is_some()
    }

    // A built-in scene is reproducible from its encoded source. Keep a
    // custom photo's exact applied pixels (the source file may have changed)
    // and evict only its uploaded copies. No advance of the rotation cursor.
    pub(crate) fn release_backdrop(&mut self, cx: &mut App) {
        let valley = self.valley.clone();
        let active = self.active.clone();
        let preview = std::mem::take(&mut self.preview);
        cx.defer(move |cx| {
            if let Some(frame) = preview.get() { cx.drop_image(frame.clone(), None); }
            if let Some(image) = valley {
                image.evict_decoded(cx);
            }
            if let Some(applied) = active {
                let original = applied.photo.render(0);
                if !Arc::ptr_eq(&original, &applied.image) {
                    cx.drop_image(original, None);
                }
                cx.drop_image(applied.image, None);
            }
        });
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn current_valley(&self) -> Option<Arc<Image>> {
        self.valley.clone()
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn cached_valley(&self, cx: &App) -> bool {
        self.valley.as_ref().is_some_and(|image| image.is_asset_cached(cx))
    }

    pub(crate) fn set_sample(&mut self, launch: Option<(String, String)>, cx: &mut Context<Self>) {
        self.sample = launch
            .map(|(title, detail)| Sample { title, detail })
            .unwrap_or_default();
        cx.notify();
    }

    pub(crate) fn backdrop(&self, height: Pixels) -> Option<AnyElement> {
        let framing = self.config.as_ref().map(|c| c.framing).unwrap_or_default();
        if let Some(active) = &self.active {
            return Some(picture(active.image.clone(), framing, height).into_any_element());
        }
        self.valley.as_ref().map(|valley| {
            let preview = self.preview.clone();
            let classic = self.classic;
            let pixels=if classic {
                include_bytes!(concat!(env!("OUT_DIR"),"/valley.bgra"))
            }else{
                include_bytes!(concat!(env!("OUT_DIR"),"/dawn.bgra"))
            };
            let image = valley.with_preview(move || crate::art::first_sky(&preview,pixels));
            div()
                .relative()
                .w_full()
                .h(height)
                .overflow_hidden()
                .child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element()
        })
    }

    pub(crate) fn instance_ribbon(&self, surface: Hsla, height:Pixels) -> Option<Div> {
        let mut framing = self
            .config
            .as_ref()
            .filter(|c| c.mode() == Mode::Custom)
            .map(|c| c.framing)
            .unwrap_or_default();
        let opacity = f32::from(framing.dim) / 120.;
        framing.fit = Fit::Cover;
        framing.dim = 0;
        let art = if let Some(active) = &self.active {
            framed_image(active.image.clone(), framing, true)
                .w_full().h(height)
                .into_any_element()
        } else {
            img(self.valley.as_ref()?.clone())
                .min_w_0().min_h_0().h(height).flex_1().rounded_r(px(14.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        };
        Some(
            div()
                .absolute()
                .top_0()
                .h(height)
                .right_0()
                .w(relative(0.52))
                .flex().items_stretch().overflow_hidden()
                .child(art)
                .child(div().absolute().inset_0().rounded_r(px(14.)).bg(linear_gradient(
                    90.,
                    linear_color_stop(surface, 0.),
                    linear_color_stop(surface.opacity(opacity), 1.),
                ))),
        )
    }

    pub(crate) fn missing_active_picture(&self) -> bool {
        self.active.is_none()
            && self.config.as_ref().is_some_and(|s| {
                s.mode() == Mode::Custom
                    && (s.active.is_some()
                        || s.rotate && self.notice.as_ref().is_some_and(Result::is_err))
            })
    }

    fn displayed_id(&self) -> Option<&str> {
        let config = self.config.as_ref()?;
        if config.mode() != Mode::Custom {
            return None;
        }
        self.active
            .as_ref()
            .map(|a| a.photo.picture.id())
            .or(config.active.as_deref())
    }

    fn choose(&mut self, purpose: Choose, w: &Window, cx: &mut Context<Self>) {
        if self.working || self.config.is_none() {
            return;
        }
        self.working = true;
        self.notice = None;
        let window = w.window_handle();
        let folder = matches!(purpose, Choose::Folder);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: matches!(purpose, Choose::Files),
            prompt: Some(
                if folder {
                    "选择图片文件夹"
                } else {
                    "选择 PNG、JPEG 或 WebP 图片"
                }
                .into(),
            ),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.working = false;
                    match result {
                        Ok(Some(paths)) if !paths.is_empty() => match purpose {
                            Choose::Files => s.collect(paths, false, cx),
                            Choose::Folder => s.collect(paths, true, cx),
                            Choose::Frame => {
                                s.open(storage::Selection::New(paths[0].clone()), w, cx)
                            }
                            Choose::Relink(asset) => {
                                s.change_library(LibraryChange::Relink(asset, paths[0].clone()), cx)
                            }
                        },
                        Ok(_) => (),
                        Err(e) => s.notice = Some(Err(e)),
                    }
                    s.advance_home_visit(cx);
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn receive(&mut self,paths:Vec<PathBuf>,folder:bool,frame:bool,w:&mut Window,cx:&mut Context<Self>){
        if self.working||self.config.is_none(){
            self.ensure_loaded(cx);
            w.push_notification("图库正在读取或保存，请完成后再拖入。",cx);
        }else if frame{
            self.open(storage::Selection::New(paths[0].clone()),w,cx)
        }else{self.collect(paths,folder,cx)}
    }

    fn collect(&mut self, paths: Vec<PathBuf>, folder: bool, cx: &mut Context<Self>) {
        let Some(expected) = self.config.clone() else {
            return;
        };
        self.working = true;
        let data = self.data.clone();
        let job = self.files.run(move || {
            if folder {
                storage::collect_folder(&data, expected, &paths[0])
            } else {
                storage::collect(&data, expected, &paths)
            }
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(config) => {
                        s.config = Some(config);
                        s.notice = Some(Ok("已存入图片库；首页画面没有改变。"));
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                s.settle(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn open(&mut self, selection: storage::Selection, w: &Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(snapshot) = self.config.clone() else {
            return;
        };
        self.working = true;
        self.notice = None;
        let data = self.data.clone();
        let cached = self.active.clone();
        let current = self.displayed_id().map(str::to_owned);
        let window = w.window_handle();
        let job = self.files.run(move || {
            let framed = match &selection {
                storage::Selection::Known(asset) if current.as_ref() == Some(&asset.id) => cached
                    .map_or_else(
                        || storage::open(&data, asset).map(|p| p.framed(snapshot.framing)),
                        Ok,
                    )
                    .map(|loaded| (loaded, snapshot.framing)),
                storage::Selection::Known(asset) => storage::open(&data, asset)
                    .map(|p| (p.framed(Framing::default()), Framing::default())),
                storage::Selection::New(path) => storage::import(path)
                    .map(|p| (p.framed(Framing::default()), Framing::default())),
                storage::Selection::Preset(preset) => {
                    let frame = if current.as_deref() == Some(preset.id()) {
                        snapshot.framing
                    } else {
                        preset.framing()
                    };
                    cached
                        .filter(|art| art.photo.picture.id() == preset.id())
                        .map_or_else(
                            || storage::open_preset(*preset).map(|p| p.framed(frame)),
                            Ok,
                        )
                        .map(|loaded| (loaded, frame))
                }
            }?;
            Ok::<_, String>((snapshot, framed))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| match result {
                    Ok((expected, (applied, framing))) => {
                        s.working = false;
                        if !s.at_home && !w.has_active_dialog(cx) {
                            s.show_draft(expected, applied, framing, w, cx);
                        }
                        s.settle(cx);
                    }
                    Err(e) => {
                        s.working = false;
                        s.notice = Some(Err(e));
                        s.settle(cx);
                    }
                })
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn frame_moment(
        &mut self,
        photo: MomentFraming,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(expected) = self.config.clone().filter(|_| !self.working) else {
            self.ensure_loaded(cx);
            return Err("首页图片库暂不可用。请稍后重试，或在设置中查看首页画面。".into());
        };
        self.show_draft(expected, photo.0, Framing::default(), w, cx);
        Ok(())
    }

    fn show_draft(
        &self,
        expected: Config,
        applied: Applied,
        framing: Framing,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let draft = cx.new(|cx| editor::Draft::new(self, owner, expected, applied, framing, w, cx));
        w.open_dialog(cx, move |d, w, cx| {
            let idle = !draft.read(cx).saving();
            d.centered()
                .w((w.viewport_size().width - px(36.)).min(px(740.)))
                .max_h(w.viewport_size().height - px(32.))
                .title("首页取景")
                .entrance(DialogEntrance::FadeSlide)
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(draft.clone())
        });
    }

    fn change_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let Some(expected) = self
            .config
            .clone()
            .filter(|c| !self.working && c.mode() != mode)
        else {
            return;
        };
        self.working = true;
        self.notice = None;
        let data = self.data.clone();
        let job = self.files.run(move || {
            let config = storage::set_mode(&data, expected, mode)?;
            let applied = pinned(&data, &config);
            Ok::<_, String>((config, applied))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                match result {
                    Ok((config, Ok(applied))) => s.install(config, applied, None, cx),
                    Ok((config, Err(e))) => s.install(
                        config,
                        None,
                        Some(Err(format!("自定义图片不可用，已显示默认山谷。{e}"))),
                        cx,
                    ),
                    Err(e) => s.notice = Some(Err(e)),
                }
                s.settle(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_preset(&mut self, preset: Preset, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(old) = self.config.clone() else {
            return;
        };
        self.working = true;
        let data = self.data.clone();
        let cached = self
            .active
            .as_ref()
            .filter(|a| a.photo.picture.id() == preset.id())
            .map(|a| a.photo.clone());
        let job = self.files.run(move || {
            let photo = cached.map_or_else(|| storage::open_preset(preset), Ok)?;
            let frame = preset.framing();
            let config = storage::select(&data, old, Some(&photo), frame)?;
            Ok::<_, String>((config, photo.framed(frame)))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok((config, image)) => s.install(config, Some(image), None, cx),
                    Err(e) => s.notice = Some(Err(e)),
                }
                s.settle(cx);
            });
        })
        .detach();
        cx.notify();
    }
    fn change_library(&mut self, change: LibraryChange, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(expected) = self.config.clone() else {
            return;
        };
        let actual = self.displayed_id().map(str::to_owned);
        self.working = true;
        self.notice = None;
        let data = self.data.clone();
        let job = self.files.run(move || {
            // A None refresh keeps the existing texture. A Some refresh
            // explicitly changes it (including to the valley on absence).
            let result = match change {
                LibraryChange::Relink(asset, path) => {
                    let (config, photo, warning) =
                        storage::relink(&data, &expected, &asset.id, &path)?;
                    let refresh = (actual.as_ref() == Some(&asset.id))
                        .then(|| Ok(Some(Applied::from_photo(photo, config.framing))));
                    (
                        config,
                        refresh,
                        warning,
                        "已重新关联本地副本；源图片与原取景参数不变。",
                    )
                }
                LibraryChange::Remove(asset) => {
                    let (config, warning) = storage::remove(&data, &expected, &asset.id)?;
                    let refresh =
                        (actual.as_ref() == Some(&asset.id)).then(|| pinned(&data, &config));
                    (config, refresh, warning, "已移除图库副本；源图片没有改动。")
                }
                LibraryChange::Rotate(enabled) => {
                    let config = storage::set_rotation(&data, &expected, enabled)?;
                    let refresh = (!enabled && actual.as_ref() != config.active.as_ref())
                        .then(|| pinned(&data, &config));
                    let label = if enabled {
                        "下次进入首页时换一张。"
                    } else {
                        "已关闭轮换，恢复固定首页画面。"
                    };
                    (config, refresh, None, label)
                }
            };
            Ok::<_, String>(result)
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                match result {
                    Ok((config, refresh, warning, label)) => {
                        let notice = Some(warning.map_or(Ok(label), Err));
                        match refresh {
                            Some(Ok(image)) => s.install(config, image, notice, cx),
                            Some(Err(e)) => s.install(
                                config,
                                None,
                                Some(Err(format!("{label} 固定图片暂不可用，已显示山谷。{e}"))),
                                cx,
                            ),
                            None => {
                                s.config = Some(config);
                                s.notice = notice;
                            }
                        }
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                s.settle(cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_remove(&mut self, asset: storage::Asset, w: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let owner = cx.weak_entity();
        w.open_alert_dialog(cx, move |d, _, _| {
            let target = asset.clone();
            let owner = owner.clone();
            d.confirm().centered().title(format!("移除「{}」的图库副本？", asset.name))
                .description("只移除启动器保存的副本。不会删除你选过的原始文件；若它正在首页显示，将改用固定图片或默认山谷。")
                .ok_text("移除副本").cancel_text("取消").ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| s.change_library(LibraryChange::Remove(target.clone()), cx));
                    true
                })
        });
    }

    fn library(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let config = self.config.as_ref()?;
        let choices: Vec<_> = config
            .assets
            .iter()
            .map(|a| Choice::new(&a.id, &a.name, ""))
            .collect();
        if choices.is_empty() {
            return None;
        }
        if self
            .library
            .as_ref()
            .is_none_or(|(old, _, _)| *old != w.window_handle())
        {
            let picker = picker::new(w, cx);
            let sub = cx.subscribe(&picker, |s, _, Confirm(id), cx| {
                s.library_target = Some(id.clone());
                cx.notify();
            });
            self.library = Some((w.window_handle(), picker, sub));
        }
        let model = &self.library.as_ref().unwrap().1;
        let target = self
            .library_target
            .as_ref()
            .and_then(|id| config.assets.iter().find(|a| &a.id == id));
        picker::sync(model, choices, target.map(|a| &a.id), w, cx);
        let busy = self.working;
        let mut library = div()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_3()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("背景图片库 · {} 张", config.assets.len())),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(rems(20.)).max_w_full().h_9().child(
                            Field::new(model)
                                .accessibility_label("选择图库图片")
                                .placeholder("选择图片以取景或管理…")
                                .search_placeholder("查找图片")
                                .disabled(busy),
                        ),
                    )
                    .children(target.cloned().map(|asset| {
                        let frame = asset.clone();
                        let relink = asset.clone();
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("scene-library-frame")
                                    .outline()
                                    .label("取景并使用…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.open(storage::Selection::Known(frame.clone()), w, cx)
                                    })),
                            )
                            .child(
                                Button::new("scene-library-relink")
                                    .ghost()
                                    .label("重新关联…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.choose(Choose::Relink(relink.clone()), w, cx)
                                    })),
                            )
                            .child(
                                Button::new("scene-library-remove")
                                    .ghost()
                                    .label("移除副本…")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.confirm_remove(asset.clone(), w, cx)
                                    })),
                            )
                    })),
            );
        if config.mode() == Mode::Custom && (config.rotate || config.assets.len() >= 2) {
            library = library.child(
                Checkbox::new("scene-rotate")
                    .label("每次进入首页换一张")
                    .checked(config.rotate)
                    .disabled(busy || !config.rotate && config.assets.len() < 2)
                    .on_click(cx.listener(|s, value, _, cx| {
                        s.change_library(LibraryChange::Rotate(*value), cx)
                    })),
            );
        }
        Some(library)
    }
}

impl Render for HomeScene {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library(w, cx);
        let current = self.displayed_id();
        let preset = current.and_then(Preset::from_id);
        let selected_asset = self.config.as_ref().and_then(|config| {
            config
                .assets
                .iter()
                .find(|a| Some(a.id.as_str()) == current)
        });
        let name = preset
            .map(Preset::name)
            .or_else(|| selected_asset.map(|a| a.name.as_str()));
        let mode = self.config.as_ref().map(Config::mode);
        let adjust = if mode == Some(Mode::Default) {
            Some(storage::Selection::Preset(Preset::landscape(self.classic)))
        } else {
            preset
                .map(storage::Selection::Preset)
                .or_else(|| selected_asset.cloned().map(storage::Selection::Known))
        };
        let rotating = self.config.as_ref().is_some_and(Config::rotates_on_visit);
        let busy = self.working;
        let choices = [
            (Mode::Default, "默认"),
            (Mode::Custom, "自定义"),
            (Mode::Off, "关闭"),
        ];
        let display = RadioGroup::horizontal("scene-display")
            .selected_index(choices.iter().position(|(m, _)| Some(*m) == mode))
            .disabled(busy || mode.is_none())
            .children(choices.map(|(_, label)| Radio::from(label)))
            .on_change(cx.listener(move |s, index: &usize, _, cx| {
                s.change_mode(choices[*index].0, cx);
            }));
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("首页画面"),
            )
            .child(display)
            .when(mode == Some(Mode::Default), |panel| {
                panel.children(cx.try_global::<crate::preferences::PreferenceOwner>().map(|p| {
                    let prefs = p.0.clone();
                    RadioGroup::horizontal("default-scene")
                        .children(["晨曦瞭望塔", "松林夕照"].map(Radio::from))
                        .selected_index(Some(usize::from(self.classic)))
                        .disabled(busy || prefs.read(cx).busy)
                        .on_change(move |i, _, cx| {
                            prefs.update(cx, |s, cx| s.save(crate::preferences::Change::ClassicValley(*i == 1), cx))
                        })
                }))
            })
            .children(
                self.backdrop(px(124.))
                    .map(|art| sample_card(art, &self.sample, cx)),
            )
            .children(mode.map(|mode| {
                let text = match (mode, name) {
                    (Mode::Off, _) => "首页不显示大图；图片库和取景设置会保留。".into(),
                    (Mode::Default, _) => "切换山谷不会清除你的图库和取景。".into(),
                    (Mode::Custom, Some(name)) if rotating => format!("当前轮换图片：{name}"),
                    (Mode::Custom, Some(name)) => format!("已选图片：{name}"),
                    (Mode::Custom, None) => "选一张图片开始取景。选定前仍显示默认山谷。".into(),
                };
                crate::settings::muted(text, cx)
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("scene-choose")
                            .outline()
                            .label("选择图片并取景…")
                            .disabled(busy || self.config.is_none())
                            .on_click(cx.listener(|s, _, w, cx| s.choose(Choose::Frame, w, cx))),
                    )
                    .child(
                        Button::new("scene-add-library")
                            .ghost()
                            .label("只存入图片库…")
                            .disabled(busy || self.config.is_none())
                            .on_click(cx.listener(|s, _, w, cx| s.choose(Choose::Files, w, cx))),
                    )
                    .child(
                        Button::new("scene-add-folder")
                            .ghost()
                            .label("从文件夹导入…")
                            .disabled(busy || self.config.is_none())
                            .on_click(cx.listener(|s, _, w, cx| s.choose(Choose::Folder, w, cx))),
                    )
                    .children(adjust.map(|selection| {
                        Button::new("scene-adjust")
                            .outline()
                            .label("调整当前取景…")
                            .tooltip("拖动画面调整焦点，可先比较效果。保存后切换到自定义取景，图库原件不变。")
                            .disabled(busy)
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.open(selection.clone(), w, cx)),
                            )
                    }))
                    .child(
                        Button::new("scene-blue-camp")
                            .ghost()
                            .label("使用蓝夜营地")
                            .disabled(busy || self.config.is_none())
                            .on_click(
                                cx.listener(|s, _, _, cx| s.apply_preset(Preset::BlueCamp, cx)),
                            ),
                    )
                    .children(
                        (self.config.is_none() || self.notice.as_ref().is_some_and(Result::is_err))
                            .then(|| {
                                Button::new("scene-retry")
                                    .ghost()
                                    .label("重新读取")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.load(cx)))
                            }),
                    ),
            );
        panel.children(library).children(if busy {
            Some(crate::settings::muted("正在准备画面…", cx))
        } else {
            self.notice.as_ref().map(|notice| match notice {
                Ok(msg) => crate::settings::muted(*msg, cx),
                Err(e) => div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            })
        })
    }
}

fn place(frame: Bounds<Pixels>, size: Size<Pixels>, framing: Framing) -> Bounds<Pixels> {
    let x = frame.size.width / size.width;
    let y = frame.size.height / size.height;
    let scale = match framing.fit {
        Fit::Cover => x.max(y),
        Fit::Contain => x.min(y),
    };
    let size = gpui_kit::size(size.width * scale, size.height * scale);
    let origin = frame.origin
        + point(
            (frame.size.width - size.width) * (f32::from(framing.x) / 100.),
            (frame.size.height - size.height) * (f32::from(framing.y) / 100.),
        );
    Bounds { origin, size }
}

fn picture(image: Arc<RenderImage>, framing: Framing, height: Pixels) -> impl IntoElement {
    framed_image(image, framing, false).w_full().h(height)
}

fn framed_image(image: Arc<RenderImage>, framing: Framing, ribbon:bool) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                return;
            }
            let pixels = image.size(0);
            let size = size(px(pixels.width.0 as f32), px(pixels.height.0 as f32));
            let target = place(bounds, size, framing);
            let (clip,corners)=if ribbon{
                (bounds,Corners{top_right:px(14.),bottom_right:px(14.),..Default::default()})
            }else{
                window.paint_quad(fill(bounds, cx.theme().background));
                (target,Default::default())
            };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                if let Err(e) =
                    window.paint_image(clip, target, corners, image.clone(), 0, false)
                {
                    ylmcl_storage::diagnostic!("home scene not painted: {e}");
                }
            });
            window.paint_quad(fill(bounds, black().opacity(f32::from(framing.dim) / 100.)));
        },
    )
}

impl Photo {
    fn framed(self, frame: Framing) -> Applied {
        let image = self.render(frame.blur);
        Applied { photo: self, image }
    }
}
