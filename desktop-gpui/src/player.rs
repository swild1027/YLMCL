pub(crate) mod archive;
mod checklist;
pub(crate) mod history;
mod home;
pub mod import;
mod keys;
pub(crate) mod library;
pub mod manage;
mod mods;
mod moments;
pub mod resources;
pub(super) mod selection;
use gpui_kit::{Image, ImageFormat};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};
use ylmcl_app::AppService;
use ylmcl_contract::{InstanceSummary, VersionCategory, VersionCover, VersionCoverKind};

#[derive(Clone)]
pub struct Row {
    pub instance: InstanceSummary,
    pub art: Arc<Image>,
    pub(crate) namesake: Option<usize>,
    automatic_category: VersionCategory,
    category_override: Option<VersionCategory>,
    favorite: bool,
    description: Option<String>,
}
impl Row {
    fn category(&self) -> VersionCategory {
        if self.automatic_category == VersionCategory::Broken {
            VersionCategory::Broken
        } else {
            self.category_override.unwrap_or(self.automatic_category)
        }
    }

    /// A visible qualifier only. Actions always capture the exact instance id.
    pub(crate) fn display_name(&self) -> String {
        display_name(&self.instance.name, self.namesake)
    }

    #[cfg(test)]
    fn read(service: &AppService, instance: InstanceSummary, issues: &mut Vec<String>) -> Self {
        let card = service.instance_card(&instance.id);
        Self::from_card(service, instance, card, issues)
    }

    fn from_card(
        service: &AppService,
        instance: InstanceSummary,
        card: Result<ylmcl_app::InstanceCard, ylmcl_contract::CommandError>,
        issues: &mut Vec<String>,
    ) -> Self {
        match card {
            Ok(card) => {
                let art = cover_art(service, &instance, &card.cover).unwrap_or_else(|message| {
                    issues.push(format!("{} · {message}", instance.name));
                    fallback(
                        &instance,
                        card.automatic_category == VersionCategory::Broken,
                    )
                });
                Self {
                    instance,
                    art,
                    namesake: None,
                    automatic_category: card.automatic_category,
                    category_override: card.category_override,
                    favorite: card.favorite,
                    description: card.description,
                }
            }
            Err(error) => {
                issues.push(format!("{} · {}", instance.name, error.message));
                Self {
                    art: fallback(&instance, true),
                    instance,
                    namesake: None,
                    automatic_category: VersionCategory::Broken,
                    category_override: None,
                    favorite: false,
                    description: None,
                }
            }
        }
    }
}
#[derive(Clone)]
pub struct Shelf {
    pub accounts: Result<ylmcl_contract::AccountsResponse, String>,
    pub login: Result<Option<ylmcl_contract::VersionLogin>, String>,
    pub rows: Arc<Vec<Row>>,
    pub selected: Option<String>,
    pub issues: Arc<[String]>,
    pub storage_attention: Option<ylmcl_app::storage_center::Area>,
}

impl Shelf {
    // The list is virtualized, but GPUI also caches every texture the player
    // scrolled past. Keep the active home cards and a bounded warm set.
    // The source stays available even if the file is later moved offline.
    pub(crate) fn trim_cover_cache(&self, home: bool, mut budget: usize, cx: &mut gpui_kit::App) {
        let mut seen = std::collections::HashSet::new();
        if home {
            seen.extend(self.visible("", false).into_iter().map(|r| r.art.id()));
        }
        let mut retired = Vec::new();
        for row in self.rows.iter() {
            let art = &row.art;
            if !seen.contains(&art.id())
                && let Some(bytes) = art.cached_still_bytes(cx)
            {
                seen.insert(art.id());
                if bytes <= budget {
                    budget -= bytes;
                } else {
                    retired.push(art.clone());
                }
            }
        }
        if !retired.is_empty() {
            cx.defer(move |cx| Image::evict_stills(&retired, cx));
        }
    }

    // GPUI's asset cache outlives a row. Reordering, switching instances or
    // deleting one of several identical covers must not evict the others.
    pub(crate) fn retire_old_art(&self, prior: &Self, cx: &mut gpui_kit::App) {
        if self.rows.len() == prior.rows.len()
            && self
                .rows
                .iter()
                .zip(&*prior.rows)
                .all(|(a, b)| Arc::ptr_eq(&a.art, &b.art))
        {
            return;
        }
        let old = retired_art(
            prior.rows.iter().map(|r| &r.art),
            self.rows.iter().map(|r| &r.art),
        );
        if !old.is_empty() {
            cx.defer(move |cx| {
                for art in old {
                    art.evict_decoded(cx);
                }
            });
        }
    }
}

fn retired_art<'a>(
    prior: impl Iterator<Item = &'a Arc<Image>>,
    current: impl Iterator<Item = &'a Arc<Image>>,
) -> Vec<Arc<Image>> {
    let mut seen: std::collections::HashSet<_> = current.map(|art| art.id()).collect();
    prior.filter(|art| seen.insert(art.id())).cloned().collect()
}

pub async fn shelf(
    service: Arc<AppService>,
    preview: Option<String>,
    previous: Option<Arc<Vec<Row>>>,
) -> Result<Shelf, String> {
    let list = service.open_instance_shelf().await.map_err(|e| e.message)?;
    tokio::task::spawn_blocking(move || {
        let mut issues: Vec<_> = list.issues.into_iter().map(|i| i.message).collect();
        // Keep per-path diagnostics in the manager but don't repeat identical
        // advice for adjacent unavailable roots on the home page.
        issues.dedup();
        let mut covers: HashMap<_, _> = previous
            .iter()
            .flat_map(|rows| rows.iter())
            .map(|row| (row.art.id(), row.art.clone()))
            .collect();
        let variants = crate::art::landmarks(list.rows.iter().map(|(v, _)| v.id.as_str()));
        let rows = list
            .rows
            .into_iter()
            .zip(variants)
            .map(|((instance, card), variant)| {
                let mut row = Row::from_card(&service, instance, card, &mut issues);
                if Arc::ptr_eq(&row.art, &crate::art::landmark(&row.instance.id)) {
                    row.art = crate::art::island(variant);
                }
                share_cover(&mut covers, &mut row.art);
                row
            })
            .collect();
        let accounts = service.accounts().map_err(|e| e.message);
        if let Err(e) = &accounts {
            issues.push(format!("启动身份：{e}"));
        }
        let mut rows: Vec<Row> = rows;
        distinguish_names(&mut rows);
        let selected = preview
            .filter(|id| rows.iter().any(|r| r.instance.id == *id))
            .or_else(|| {
                rows.iter()
                    .find(|row| row.instance.selected)
                    .map(|row| row.instance.id.clone())
            });
        let login = match selected
            .as_ref()
            .or_else(|| rows.first().map(|r| &r.instance.id))
        {
            Some(id) => selection::login_for(&service, id),
            None => Ok(None),
        };
        Shelf {
            accounts,
            login,
            rows: Arc::new(rows),
            selected,
            issues: issues.into(),
            storage_attention: list.storage_attention,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

pub(crate) fn display_name(name: &str, namesake: Option<usize>) -> String {
    match namesake {
        Some(n) => format!("{name} · 同名 {n}"),
        None => name.to_owned(),
    }
}

/// Assign ordinals before filtering out uninstalled or incompatible instances.
/// A number is only a presentation hint. Stable IDs remain the only keys.
pub(crate) fn namesakes<'a>(
    items: impl ExactSizeIterator<Item = (&'a str, &'a str)>,
) -> Vec<Option<usize>> {
    let mut out = vec![None; items.len()];
    let mut groups = HashMap::<&str, Vec<_>>::new();
    for (ix, (name, id)) in items.enumerate() {
        groups.entry(name.trim()).or_default().push((ix, id));
    }
    for mut copies in groups.into_values().filter(|rows| rows.len() > 1) {
        copies.sort_unstable_by_key(|(_, id)| *id);
        for (number, (ix, _)) in copies.into_iter().enumerate() {
            out[ix] = Some(number + 1)
        }
    }
    out
}

fn distinguish_names(rows: &mut [Row]) {
    let numbers = namesakes(
        rows.iter()
            .map(|r| (r.instance.name.as_str(), r.instance.id.as_str())),
    );
    for (row, n) in rows.iter_mut().zip(numbers) {
        row.namesake = n
    }
}

#[cfg(test)]
mod namesake_tests {
    #[test]
    fn numbers_are_sorted_by_id_even_if_one_game_will_be_filtered_out() {
        let ids = [
            ("峡谷", "03"),
            ("田园", "02"),
            (" 峡谷 ", "01"),
            ("峡谷", "02"),
        ];
        assert_eq!(
            super::namesakes(ids.into_iter()),
            [Some(3), None, Some(1), Some(2)]
        );
    }
}

/// Share only after the ordinary per-instance read and format validation.
/// A content hash is a lookup aid, not permission to reuse another cover.
fn share_cover(covers: &mut HashMap<u64, Arc<Image>>, art: &mut Arc<Image>) {
    if let Some(previous) = covers
        .get(&art.id())
        .filter(|previous| previous.format == art.format && previous.bytes == art.bytes)
    {
        *art = previous.clone();
    } else {
        covers.insert(art.id(), art.clone());
    }
}

fn cover_art(
    service: &AppService,
    row: &InstanceSummary,
    cover: &VersionCover,
) -> Result<Arc<Image>, String> {
    if let Some(path) = &cover.image_path {
        let bytes = service
            .read_version_cover(&row.id, path)
            .map_err(|e| e.message)?;
        let format = image_format(&bytes).ok_or("无法读取封面图片")?;
        // All three views draw this art at most 64 logical pixels wide.
        // Downsample only on a cache miss, after orientation / frame composition.
        Ok(Arc::new(Image::from_bytes(format, bytes).into_icon()))
    } else {
        Ok(fallback(row, cover.kind == VersionCoverKind::Broken))
    }
}
// The service has already authorized the path and bounded the image. Old
// launcher filenames can say PNG while the original artwork is actually GIF.
fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => Some(ImageFormat::Png),
        image::ImageFormat::Jpeg => Some(ImageFormat::Jpeg),
        image::ImageFormat::WebP => Some(ImageFormat::Webp),
        image::ImageFormat::Gif => Some(ImageFormat::Gif),
        _ => None,
    }
}
fn fallback(row: &InstanceSummary, broken: bool) -> Arc<Image> {
    macro_rules! png {
        ($file:literal) => {
            include_bytes!(concat!("../../frontend/src/assets/covers/", $file)) as &[u8]
        };
    }
    // Asset identity belongs to the built-in illustration, not the shelf refresh.
    // Sharing it lets the native image cache keep one decode/atlas entry per glyph.
    static BUILTIN: LazyLock<[Arc<Image>; 6]> = LazyLock::new(|| {
        [
            png!("crafting_table.png"),
            png!("Fabric.png"),
            png!("Anvil.png"),
            png!("NeoForge.png"),
            png!("Quilt.png"),
            png!("RedstoneBlock.png"),
        ]
        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
    });
    let loader = row
        .components
        .iter()
        .find(|c| c.id != "game")
        .map(|c| c.id.as_str());
    if !broken && loader.is_none() {
        return crate::art::landmark(&row.id);
    }
    let index = match (broken, loader) {
        (true, _) => 5,
        (_, Some("fabric")) => 1,
        (_, Some("forge")) => 2,
        (_, Some("neoforge")) => 3,
        (_, Some("quilt")) => 4,
        _ => 0,
    };
    BUILTIN[index].clone()
}

pub fn subtitle(item: &InstanceSummary) -> String {
    item.components
        .iter()
        .map(|part| {
            format!(
                "{} {}",
                match part.id.as_str() {
                    "game" => "Minecraft",
                    "fabric" => "Fabric",
                    "forge" => "Forge",
                    "neoforge" => "NeoForge",
                    "quilt" => "Quilt",
                    name => name,
                },
                part.version
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
pub fn state_label(item: &InstanceSummary) -> &'static str {
    if item.installed && item.source.id == "local-version" {
        "本机版本"
    } else if item.installed {
        "已安装"
    } else {
        "待安装"
    }
}
impl Shelf {
    pub fn current(&self) -> Option<&Row> {
        self.selected
            .as_ref()
            .and_then(|id| self.rows.iter().find(|r| &r.instance.id == id))
            .or_else(|| self.rows.first())
    }
    /// A short shelf is for recognition, not an arbitrary first page. Even a
    /// selection from the tail of the library remains visible when it closes.
    pub fn visible(&self, query: &str, full: bool) -> Vec<&Row> {
        let q = query.trim().to_lowercase();
        if !q.is_empty() {
            return self
                .rows
                .iter()
                .filter(|r| {
                    format!("{} {}", r.instance.name, subtitle(&r.instance))
                        .to_lowercase()
                        .contains(&q)
                })
                .collect();
        }
        if full {
            return self.rows.iter().collect();
        }
        let mut rows: Vec<_> = self.rows.iter().take(3).collect();
        if let Some(selected) = self.current()
            && !rows.iter().any(|r| r.instance.id == selected.instance.id)
        {
            rows.pop();
            rows.push(selected)
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retire_only_the_last_copy_of_an_unused_cover() {
        let a = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1]));
        let b = Arc::new(Image::from_bytes(ImageFormat::Png, vec![2]));
        let c = Arc::new(Image::from_bytes(ImageFormat::Png, vec![3]));
        let prior = [&a, &a, &b, &c];
        assert!(retired_art(prior.into_iter(), [&b, &c, &a].into_iter()).is_empty());
        let unused = retired_art(prior.into_iter(), [&c, &b].into_iter());
        assert_eq!(unused.len(), 1);
        assert!(Arc::ptr_eq(&unused[0], &a));
        assert_eq!(retired_art(prior.into_iter(), std::iter::empty()).len(), 3);
    }

    #[test]
    fn shared_covers_do_not_hide_content_changes_or_hash_collisions() {
        let original = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        let mut cache = HashMap::from([(original.id(), original.clone())]);
        let mut same = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        share_cover(&mut cache, &mut same);
        assert!(Arc::ptr_eq(&same, &original));

        let mut collision = Image::from_bytes(ImageFormat::Png, vec![3, 2, 1]);
        collision.id = original.id();
        let mut changed = Arc::new(collision);
        share_cover(&mut cache, &mut changed);
        assert!(!Arc::ptr_eq(&changed, &original));
        assert_eq!(changed.bytes, [3, 2, 1]);
    }
    use ylmcl_app::AppConfig;
    use ylmcl_contract::CreateInstanceRequest;

    #[test]
    fn gif_pack_art_is_preserved_regardless_of_its_filename() {
        assert!(matches!(image_format(b"GIF89a"), Some(ImageFormat::Gif)));
        assert!(matches!(image_format(b"GIF87a"), Some(ImageFormat::Gif)));
        assert!(image_format(b"<svg/>").is_none());
    }
    #[test]
    fn preview_is_temporary_and_a_missing_preview_falls_back_without_writing() {
        let data = tempfile::tempdir().unwrap();
        let config = AppConfig {
            data_dir: Some(data.path().to_owned()),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let service = Arc::new(AppService::new(config.clone()).unwrap());
            let a = service
                .create_instance(CreateInstanceRequest::new("First", "1.21.1"))
                .unwrap();
            let b = service
                .create_instance(CreateInstanceRequest::new("Second", "1.21.11"))
                .unwrap();
            let original = std::fs::read(data.path().join("launcher.json")).unwrap();
            let view = shelf(service.clone(), Some(b.id.clone()), None)
                .await
                .unwrap();
            assert_eq!(view.rows.len(), 2);
            assert_eq!(view.selected.as_deref(), Some(b.id.as_str()));
            let missing = shelf(service.clone(), Some("missing-id".into()), None)
                .await
                .unwrap();
            assert_eq!(missing.selected.as_deref(), Some(a.id.as_str()));
            assert_eq!(
                std::fs::read(data.path().join("launcher.json")).unwrap(),
                original
            );
            drop(service);
            let reopened = Arc::new(AppService::new(config).unwrap());
            assert_eq!(
                shelf(reopened, None, None).await.unwrap().selected,
                Some(a.id)
            );
        });
    }
}
