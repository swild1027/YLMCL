//! Only v1 preference fields we own are applied. Assets stay in their own
//! libraries, and only a reference which resolves here may be selected.
use crate::{
    home_layout::{Layout, store as layout},
    home_scene::{Fit, Preset, storage as scene},
    music::storage as music,
    notices::store as notices,
    player_chrome::{Nav, store as chrome},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Group {
    Layout,
    Scene,
    Chrome,
    Music,
    Notices,
}

impl Group {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Layout => "主页内容",
            Self::Scene => "首页画面与取景",
            Self::Chrome => "标题栏与导航",
            Self::Music => "背景音乐偏好",
            Self::Notices => "更新与公告偏好",
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Changes(Vec<Change>);

#[derive(Clone)]
enum Change {
    Layout(layout::Config, layout::Config),
    Scene(scene::Config, scene::Config),
    Chrome(chrome::Config, chrome::Config),
    Music(music::Config, music::Config),
    Notices(notices::Settings, notices::Settings),
}

impl Change {
    fn group(&self) -> Group {
        match self {
            Self::Layout(..) => Group::Layout,
            Self::Scene(..) => Group::Scene,
            Self::Chrome(..) => Group::Chrome,
            Self::Music(..) => Group::Music,
            Self::Notices(..) => Group::Notices,
        }
    }

    fn matches_baseline(&self, root: &Path) -> Result<bool, String> {
        Ok(match self {
            Self::Layout(old, _) => layout::load(root)? == *old,
            Self::Scene(old, _) => scene::read(root)? == *old,
            Self::Chrome(old, _) => chrome::load(root)? == *old,
            Self::Music(old, _) => music::read(root)? == *old,
            Self::Notices(old, _) => notices::load(root)? == *old,
        })
    }

    fn write(&self, root: &Path, forward: bool) -> Result<(), String> {
        match self {
            Self::Layout(a, b) => {
                let (expected, next) = sides(forward, a, b);
                layout::save(root, expected, next)
            }
            Self::Scene(a, b) => {
                let (expected, next) = sides(forward, a, b);
                scene::restore_selection(root, expected, next)
            }
            Self::Chrome(a, b) => {
                let (expected, next) = sides(forward, a, b);
                chrome::save(root, expected, next)
            }
            Self::Music(a, b) => {
                let (expected, next) = sides(forward, a, b);
                music::restore_options(root, expected, next.options)
            }
            Self::Notices(a, b) => {
                let (expected, next) = sides(forward, a, b);
                notices::save(root, expected, next.clone()).map(|_| ())
            }
        }
    }

    fn comparison(&self) -> (&'static str, String, String) {
        let (before, after) = match self {
            Self::Layout(a, b) => {
                let (mut before, mut after) =
                    (describe_layout(&a.layout), describe_layout(&b.layout));
                if a.source != b.source {
                    let title = |source: &layout::Source| match source {
                        layout::Source::BuiltIn => "预设布局",
                        layout::Source::Local => "本机布局",
                        layout::Source::Subscription { .. } => "订阅布局",
                    };
                    before = format!("{} · {before}", title(&a.source));
                    after = format!("{} · {after}", title(&b.source));
                }
                (before, after)
            }
            Self::Scene(a, b) => (describe_scene(a), describe_scene(b)),
            Self::Chrome(a, b) => {
                let mut after = describe_chrome(b);
                if a.image != b.image && b.image.is_some() {
                    after.push_str(" · 改用另一张本机图");
                }
                (describe_chrome(a), after)
            }
            Self::Music(a, b) => (describe_music(&a.options), describe_music(&b.options)),
            Self::Notices(a, b) => {
                let (mut before, mut after) = (describe_notices(a), describe_notices(b));
                if a.feed != b.feed {
                    before.push_str(" · 已配置通知源");
                    after.push_str(" · 不配置通知源");
                }
                (before, after)
            }
        };
        (self.group().label(), before, after)
    }
}

fn describe_layout(value: &Layout) -> String {
    let names: Vec<_> = value
        .shelves(true, true)
        .map(|s| match s {
            crate::home_layout::Shelf::Library => "我的游戏",
            crate::home_layout::Shelf::Resources => "探索资源",
        })
        .collect();
    let shelves = if names.is_empty() {
        "只看启动".into()
    } else {
        names.join("、")
    };
    match value.note() {
        Some(note) => format!("{shelves} · 留言：{note}"),
        None => shelves,
    }
}

fn describe_scene(value: &scene::Config) -> String {
    let art = match (value.mode(), value.saved_picture_name(), value.rotate) {
        (scene::Mode::Custom, _, _) => value.scene_name().to_owned(),
        (_, Some(name), _) => format!("{} · 保留的图片：{name}", value.scene_name()),
        (_, None, true) => format!("{} · 保留图库取景", value.scene_name()),
        (_, None, false) => return value.scene_name().to_owned(),
    };
    let f = value.framing;
    format!(
        "{art} · {} · 取景 {}/{} · 暗度 {}% · 模糊 {}{}",
        if f.fit == Fit::Cover {
            "铺满"
        } else {
            "保留整图"
        },
        f.x,
        f.y,
        f.dim,
        f.blur,
        if value.rotate { " · 轮换" } else { "" }
    )
}

fn describe_chrome(value: &chrome::Config) -> String {
    let title = if value.title.is_empty() {
        "无自定义标题"
    } else {
        &value.title
    };
    let hidden: Vec<_> = Nav::ALL
        .into_iter()
        .filter_map(|(nav, name)| value.hidden.contains(&nav).then_some(name))
        .collect();
    let hidden = if hidden.is_empty() {
        "显示全部入口".into()
    } else {
        format!("隐藏 {}", hidden.join("、"))
    };
    format!(
        "{title} · {} · {} · {hidden}",
        if value.align == chrome::Align::Center {
            "居中"
        } else {
            "靠左"
        },
        if value.image.is_some() {
            "有标题栏图片"
        } else {
            "无标题栏图片"
        }
    )
}

fn describe_music(value: &music::Options) -> String {
    format!(
        "音量 {}% · {} · {} · {}",
        value.volume,
        if value.shuffle { "随机" } else { "顺序" },
        if value.autoplay {
            "启动时播放"
        } else {
            "手动播放"
        },
        if value.pause_in_game {
            "游戏期间暂停"
        } else {
            "游戏期间继续播放"
        }
    )
}

fn describe_notices(value: &notices::Settings) -> String {
    let selected: Vec<_> = [
        (value.releases, "Minecraft 正式版"),
        (value.snapshots, "Minecraft 快照"),
        (value.updates, "启动器新版"),
    ]
    .into_iter()
    .filter_map(|(enabled, label)| enabled.then_some(label))
    .collect();
    let releases = if selected.is_empty() {
        "不检查版本".into()
    } else {
        selected.join("、")
    };
    let announcements = match value.announcements {
        notices::AnnouncementMode::Off => "不提醒公告",
        notices::AnnouncementMode::Important => "仅重要公告",
        notices::AnnouncementMode::All => "全部公告",
    };
    format!("{releases} · {announcements}")
}

fn sides<'a, T>(forward: bool, a: &'a T, b: &'a T) -> (&'a T, &'a T) {
    if forward { (a, b) } else { (b, a) }
}

impl Changes {
    pub(super) fn groups(&self) -> impl Iterator<Item = Group> + '_ {
        self.0.iter().map(Change::group)
    }

    pub(super) fn comparisons(&self) -> impl Iterator<Item = (&'static str, String, String)> + '_ {
        self.0.iter().map(Change::comparison)
    }

    pub(super) fn preflight(&self, root: &Path) -> Result<(), String> {
        for change in &self.0 {
            if !change.matches_baseline(root)? {
                return Err(format!(
                    "{}已在其他窗口改变，请重新预览。",
                    change.group().label()
                ));
            }
        }
        Ok(())
    }

    pub(super) fn apply(&self, root: &Path) -> Result<(), String> {
        for (index, change) in self.0.iter().enumerate() {
            if let Err(e) = change.write(root, true) {
                let mut result = format!("无法应用{}：{e}", change.group().label());
                for previous in self.0[..index].iter().rev() {
                    if let Err(e) = previous.write(root, false) {
                        result.push_str(&format!(
                            "；{}未能恢复，请重新核对：{e}",
                            previous.group().label()
                        ));
                    }
                }
                return Err(result);
            }
        }
        Ok(())
    }
}

pub(super) fn reset(root: &Path, group: super::ResetGroup) -> Result<Changes, String> {
    use super::ResetGroup;
    let mut changes = Changes::default();
    match group {
        ResetGroup::Appearance => {
            let previous = layout::load(root)?;
            let next = layout::Config::default();
            if previous != next {
                changes.0.push(Change::Layout(previous, next));
            }
            let previous = scene::read(root)?;
            let next = scene::Config {
                assets: previous.assets.clone(),
                ..Default::default()
            };
            if previous != next {
                changes.0.push(Change::Scene(previous, next));
            }
        }
        ResetGroup::MusicWindowNav => {
            let previous = chrome::load(root)?;
            let next = chrome::Config::default();
            if previous != next {
                changes.0.push(Change::Chrome(previous, next));
            }
            let previous = music::read(root)?;
            let mut next = previous.clone();
            next.options = music::Options::default();
            if previous != next {
                changes.0.push(Change::Music(previous, next));
            }
        }
        ResetGroup::Notices => {
            let previous = notices::load(root)?;
            let next = notices::Settings::default();
            if previous != next {
                changes.0.push(Change::Notices(previous, next));
            }
        }
        ResetGroup::Community
        | ResetGroup::Launch
        | ResetGroup::Transfers
        | ResetGroup::Isolation => (),
    }
    Ok(changes)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Portable {
    layout: Option<Layout>,
    picture: Option<String>,
    picture_mode: Option<scene::Mode>,
    rotate: Option<bool>,
    fit: Option<Fit>,
    x: Option<f64>,
    y: Option<f64>,
    dim: Option<f64>,
    blur: Option<f64>,
    title: Option<String>,
    title_align: Option<chrome::Align>,
    title_image: Option<String>,
    hidden: Option<BTreeSet<Nav>>,
    volume: Option<f64>,
    shuffle: Option<bool>,
    autoplay: Option<bool>,
    pause_in_game: Option<bool>,
    releases: Option<bool>,
    snapshots: Option<bool>,
    updates: Option<bool>,
    announcements: Option<notices::AnnouncementMode>,
}

fn round(value: Option<f64>, old: u8, max: u8, label: &str) -> Result<u8, String> {
    match value {
        None => Ok(old),
        Some(value) if (0. ..=f64::from(max)).contains(&value) => Ok(value.round() as u8),
        Some(_) => Err(format!("备份中的{label}超出范围。")),
    }
}

fn local_image(root: &Path, gallery: &scene::Config, reference: &str) -> Option<String> {
    let id = uuid::Uuid::parse_str(reference).ok()?.simple().to_string();
    gallery
        .assets
        .iter()
        .any(|a| a.id == id && scene::is_present(root, a))
        .then_some(id)
}

pub(super) fn preview(
    root: &Path,
    fields: &Map<String, Value>,
    notes: &mut Vec<&'static str>,
) -> Result<Changes, String> {
    let p: Portable = serde_json::from_value(Value::Object(fields.clone()))
        .map_err(|e| format!("工作台偏好无效：{e}"))?;
    let mut changes = Changes::default();
    if let Some(mut layout) = p.layout {
        layout.validate()?;
        layout.normalize_note();
        let old = layout::load(root)?;
        if old.layout != layout {
            if matches!(old.source, layout::Source::Subscription { .. }) {
                notes
                    .push("本机首页已使用订阅布局，保留当前订阅及画面。可从「主页内容」单独替换。");
            } else {
                changes.0.push(Change::Layout(
                    old,
                    layout::Config {
                        layout,
                        source: layout::Source::Local,
                    },
                ));
            }
        }
    }
    if p.picture.is_some()
        || p.picture_mode.is_some()
        || p.rotate.is_some()
        || p.fit.is_some()
        || p.x.is_some()
        || p.y.is_some()
        || p.dim.is_some()
        || p.blur.is_some()
    {
        let old = scene::read(root)?;
        let mut next = old.clone();
        let mut source_missing = false;
        let has_picture_field = p.picture.is_some();
        if let Some(reference) = p.picture {
            if reference.is_empty() {
                next.active = None;
            } else if Preset::from_id(&reference).is_some() {
                next.active = Some(reference);
            } else if let Some(id) = local_image(root, &old, &reference) {
                next.active = Some(id);
            } else {
                source_missing = true;
                notes.push("备份中的首页图片在本机不可用，保留本机首页图片与取景。");
            }
        }
        if !source_missing {
            if has_picture_field || p.picture_mode.is_some() {
                next.display = p.picture_mode;
            }
            next.rotate = p.rotate.unwrap_or(old.rotate);
            next.framing.fit = p.fit.unwrap_or(old.framing.fit);
            next.framing.x = round(p.x, old.framing.x, 100, "水平取景")?;
            next.framing.y = round(p.y, old.framing.y, 100, "垂直取景")?;
            next.framing.dim = round(p.dim, old.framing.dim, 85, "画面暗度")?;
            next.framing.blur = round(p.blur, old.framing.blur, 16, "画面模糊")?;
        } else if matches!(
            p.picture_mode,
            Some(scene::Mode::Off | scene::Mode::Default)
        ) {
            // A missing portable image must not prevent selecting a mode
            // that does not display the custom image at all.
            next.display = p.picture_mode;
        }
        if next != old {
            changes.0.push(Change::Scene(old, next));
        }
    }
    if p.title.is_some() || p.title_align.is_some() || p.title_image.is_some() || p.hidden.is_some()
    {
        let old = chrome::load(root)?;
        let mut next = old.clone();
        if let Some(title) = p.title {
            next.title = title.trim().to_owned();
        }
        if let Some(align) = p.title_align {
            next.align = align;
        }
        if let Some(hidden) = p.hidden {
            next.hidden = hidden;
        }
        if let Some(reference) = p.title_image {
            if reference.is_empty() {
                next.image = None;
            } else if let Some(id) = local_image(root, &scene::read(root)?, &reference) {
                next.image = Some(id);
            } else {
                notes.push("本机没有备份引用的标题栏图片，保留现有标题栏图片。");
            }
        }
        next.validate()?;
        if next != old {
            changes.0.push(Change::Chrome(old, next));
        }
    }
    if p.volume.is_some()
        || p.shuffle.is_some()
        || p.autoplay.is_some()
        || p.pause_in_game.is_some()
    {
        let old = music::read(root)?;
        let mut next = old.clone();
        next.options.volume = round(p.volume, old.options.volume, 100, "音乐音量")?;
        next.options.shuffle = p.shuffle.unwrap_or(old.options.shuffle);
        next.options.autoplay = p.autoplay.unwrap_or(old.options.autoplay);
        next.options.pause_in_game = p.pause_in_game.unwrap_or(old.options.pause_in_game);
        if old != next {
            changes.0.push(Change::Music(old, next));
        }
    }
    if p.releases.is_some()
        || p.snapshots.is_some()
        || p.updates.is_some()
        || p.announcements.is_some()
    {
        let old = notices::load(root)?;
        let next = notices::Settings {
            releases: p.releases.unwrap_or(old.releases),
            snapshots: p.snapshots.unwrap_or(old.snapshots),
            updates: p.updates.unwrap_or(old.updates),
            announcements: p.announcements.unwrap_or(old.announcements),
            feed: old.feed.clone(),
        };
        if old != next {
            changes.0.push(Change::Notices(old, next));
        }
    }
    if fields
        .get("pictures")
        .and_then(Value::as_array)
        .is_some_and(|v| !v.is_empty())
        || fields
            .get("tracks")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
    {
        notes.push("旧版首页图片与曲目清单不替换本机媒体库；可另外导入媒体迁移包。");
    }
    if ["feed", "homeUrl"].into_iter().any(|key| {
        fields
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    }) {
        notes.push("备份中的订阅地址不启用、不迁入；本机已配置的地址不变。");
    }
    Ok(changes)
}

fn legacy_reference(id: Option<&str>) -> String {
    id.and_then(|id| uuid::Uuid::parse_str(id).ok())
        .map(|id| id.hyphenated().to_string())
        .unwrap_or_default()
}

pub(super) fn export(root: &Path) -> Result<Map<String, Value>, String> {
    let layout = layout::load(root)?.layout;
    let scene = scene::read(root)?;
    let chrome = chrome::load(root)?;
    let notices = notices::load(root)?;
    let music = music::read(root)?.options;
    let picture = scene
        .active
        .as_deref()
        .filter(|id| Preset::from_id(id).is_some())
        .map(str::to_owned)
        .unwrap_or_else(|| legacy_reference(scene.active.as_deref()));
    let Value::Object(mut fields) = json!({
        "layout": layout, "homeMode": "local",
        "picture": picture, "rotate": scene.rotate,
        "fit": scene.framing.fit, "x": scene.framing.x, "y": scene.framing.y,
        "dim": scene.framing.dim, "blur": scene.framing.blur,
        "title": chrome.title, "titleAlign": chrome.align,
        "titleImage": legacy_reference(chrome.image.as_deref()), "hidden": chrome.hidden,
        "volume": music.volume, "shuffle": music.shuffle,
        "autoplay": music.autoplay, "pauseInGame": music.pause_in_game,
        "releases": notices.releases, "snapshots": notices.snapshots,
        "updates": notices.updates, "announcements": notices.announcements,
    }) else {
        unreachable!("known JSON object")
    };
    if let Some(mode) = scene.display {
        fields.insert("pictureMode".into(), json!(mode));
    }
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(fields: Value) -> Map<String, Value> {
        fields.as_object().unwrap().clone()
    }

    #[test]
    fn blue_camp_settings_backup_keeps_the_known_preset_without_assets() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let fields =
            fixture(json!({ "picture": "blue-camp", "fit": "contain", "x": 60, "dim": 8 }));
        let mut notes = Vec::new();
        let change = preview(root, &fields, &mut notes).unwrap();
        assert!(notes.is_empty());
        assert!(scene::read(root).unwrap().active.is_none());
        change.preflight(root).unwrap();
        change.apply(root).unwrap();
        let cfg = scene::read(root).unwrap();
        assert_eq!(cfg.active.as_deref(), Some("blue-camp"));
        assert_eq!(cfg.framing.fit, Fit::Contain);
        assert!(cfg.assets.is_empty());
        assert_eq!(export(root).unwrap()["picture"], "blue-camp");
    }

    #[test]
    fn settings_backup_keeps_off_mode_and_the_saved_custom_framing() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let fields = fixture(json!({
            "picture": "blue-camp", "pictureMode": "off", "fit": "contain", "x": 60
        }));
        let mut notes = Vec::new();
        preview(source.path(), &fields, &mut notes)
            .unwrap()
            .apply(source.path())
            .unwrap();
        let exported = export(source.path()).unwrap();
        assert_eq!(exported["pictureMode"], "off");
        assert_eq!(exported["picture"], "blue-camp");
        preview(target.path(), &exported, &mut notes)
            .unwrap()
            .apply(target.path())
            .unwrap();
        assert!(notes.is_empty());
        let restored = scene::read(target.path()).unwrap();
        assert_eq!(restored.mode(), scene::Mode::Off);
        assert_eq!(restored.active.as_deref(), Some("blue-camp"));
        assert_eq!(restored.framing.fit, Fit::Contain);
        assert_eq!(restored.framing.x, 60);
        assert!(describe_scene(&restored).starts_with("关闭 · 保留的图片：蓝夜营地"));
    }

    #[test]
    fn v1_round_trip_preserves_local_sources_libraries_and_unset_fields() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let gallery = root.join("native-desktop/home-scene");
        let images = gallery.join("images");
        let id = "a0000000000040008000000000000001";
        fs::create_dir_all(&images).unwrap();
        let image = images.join(format!("{id}.image"));
        let photo = include_bytes!("../../../../frontend/src/assets/covers/Grass.png");
        fs::write(&image, photo).unwrap();
        fs::write(
            gallery.join("scene.json"),
            serde_json::to_vec(&json!({
                "assets":[{"id":id, "name":"本机图.png"}]
            }))
            .unwrap(),
        )
        .unwrap();
        let src = "https://publisher.invalid/this-machine-layout";
        let before_layout = layout::Config {
            layout: Layout::default(),
            source: layout::Source::Subscription {
                address: src.into(),
            },
        };
        layout::save(root, &layout::Config::default(), &before_layout).unwrap();
        let notice_path = root.join("native-desktop/notices.json");
        fs::write(&notice_path, serde_json::to_vec(&json!({
            "settings":{"feed":"https://publisher.invalid/this-machine-notices","snapshots":true},
            "seen":[["release","1.20.1"]]
        })).unwrap()).unwrap();
        let mut notes = Vec::new();
        let fields = fixture(json!({
            "layout":{"library":false,"resources":false,"order":"resources","note":"外部备份"},
            "homeUrl":"https://elsewhere.invalid/wont-be-fetched",
            "feed":"https://elsewhere.invalid/wont-be-fetched",
            "picture":"a0000000-0000-4000-8000-000000000001",
            "rotate":true, "fit":"contain", "x":32.4,
            "title":"铁路日记","titleAlign":"center","hidden":["java"], "titleImage":"missing",
            "volume":18.4, "autoplay":true, "releases":true, "announcements":"important",
            "tracks":[{"id":"elsewhere","name":"不进本机音乐库"}]
        }));
        let plan = preview(root, &fields, &mut notes).unwrap();
        assert!(!plan.groups().any(|group| group == Group::Layout));
        assert_eq!(scene::read(root).unwrap().active, None);
        plan.preflight(root).unwrap();
        plan.apply(root).unwrap();
        assert_eq!(layout::load(root).unwrap(), before_layout);
        let scene = scene::read(root).unwrap();
        assert_eq!(scene.active.as_deref(), Some(id));
        assert_eq!(scene.framing.x, 32);
        assert!(scene.rotate);
        assert_eq!(fs::read(image).unwrap(), photo);
        let chrome = chrome::load(root).unwrap();
        assert_eq!(chrome.title, "铁路日记");
        assert!(chrome.image.is_none());
        assert_eq!(music::read(root).unwrap().options.volume, 18);
        let n = notices::load(root).unwrap();
        assert!(n.releases && n.snapshots && n.feed.contains("this-machine-notices"));
        let notice: Value = serde_json::from_slice(&fs::read(notice_path).unwrap()).unwrap();
        assert_eq!(notice["seen"], json!([["release", "1.20.1"]]));
        let exported = Value::Object(export(root).unwrap());
        let text = exported.to_string();
        assert!(!text.contains("this-machine"));
        for private in ["feed", "homeUrl", "tracks", "pictures", "seen"] {
            assert!(exported.get(private).is_none());
        }
        assert_eq!(exported["picture"], "a0000000-0000-4000-8000-000000000001");
        assert_eq!(exported["volume"], 18);
        assert!(
            preview(root, exported.as_object().unwrap(), &mut Vec::new())
                .unwrap()
                .groups()
                .next()
                .is_none()
        );
        assert!(
            notes
                .iter()
                .any(|s| s.contains("已有") || s.contains("已使用订阅"))
        );
    }

    #[test]
    fn a_late_conflict_restores_earlier_groups_without_overwriting_the_new_owner() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let doc = fixture(json!({
            "layout":{"library":false,"resources":false,"order":"library","note":"用于比较"},
            "title":"来自备份"
        }));
        let plan = preview(root, &doc, &mut Vec::new()).unwrap();
        plan.preflight(root).unwrap();
        let other = chrome::Config {
            title: "来自另一个窗口".into(),
            ..Default::default()
        };
        chrome::save(root, &chrome::Config::default(), &other).unwrap();
        let error = plan.apply(root).unwrap_err();
        assert!(error.contains("无法应用标题栏与导航"), "{error}");
        assert_eq!(layout::load(root).unwrap(), layout::Config::default());
        assert_eq!(chrome::load(root).unwrap(), other);
    }
}
