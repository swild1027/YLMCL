pub(crate) mod archive;
mod checklist;
pub(crate) mod history;
mod home;
pub mod import;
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
use ylmcl_contract::{
    InstanceSummary, SelectInstanceRequest, VersionCategory, VersionCover, VersionCoverKind,
};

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
        match self.namesake {
            Some(n) => format!("{} · 同名 {n}", self.instance.name),
            None => self.instance.name.clone(),
        }
    }

    fn read(service: &AppService, instance: InstanceSummary, issues: &mut Vec<String>) -> Self {
        match service.instance_card(&instance.id) {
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
}

pub async fn shelf(
    service: Arc<AppService>,
    select: Option<selection::Choice>,
    previous: Option<Arc<Vec<Row>>>,
) -> Result<Shelf, String> {
    if let Some(selection::Choice::Save(ref id)) = select {
        let id = id.clone();
        let service = service.clone();
        tokio::task::spawn_blocking(move || {
            service.select_instance(SelectInstanceRequest { instance_id: id })
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.message)?;
    }
    let list = service.open_instances().await.map_err(|e| e.message)?;
    tokio::task::spawn_blocking(move || {
        let mut issues: Vec<_> = list.issues.into_iter().map(|i| i.message).collect();
        let mut covers: HashMap<_, _> = previous
            .iter()
            .flat_map(|rows| rows.iter())
            .map(|row| (row.art.id(), row.art.clone()))
            .collect();
        let variants = crate::art::landmarks(list.instances.iter().map(|v| v.id.as_str()));
        let rows = list
            .instances
            .into_iter()
            .zip(variants)
            .map(|(instance, variant)| {
                let mut row = Row::read(&service, instance, &mut issues);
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
        let selected = match select {
            Some(selection::Choice::Preview(id)) if rows.iter().any(|r| r.instance.id == id) => {
                Some(id)
            }
            _ => list.selected_instance_id,
        };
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
        }
    })
    .await
    .map_err(|e| e.to_string())
}

fn distinguish_names(rows: &mut [Row]) {
    // Do not renumber the visible matches when the library filter changes.
    let mut names = HashMap::new();
    for (i, row) in rows.iter_mut().enumerate() {
        row.namesake = None;
        names
            .entry(row.instance.name.trim())
            .or_insert_with(Vec::new)
            .push(i);
    }
    let duplicates = names
        .into_values()
        .filter(|v| v.len() > 1)
        .collect::<Vec<_>>();
    for mut copies in duplicates {
        copies.sort_unstable_by_key(|&i| &rows[i].instance.id);
        for (index, i) in copies.into_iter().enumerate() {
            rows[i].namesake = Some(index + 1);
        }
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
        Ok(Arc::new(Image::from_bytes(format, bytes)))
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
    fn native_selection_survives_reopen_and_rejects_an_unknown_id() {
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
            let view = shelf(
                service.clone(),
                Some(selection::Choice::Save(b.id.clone())),
                None,
            )
            .await
            .unwrap();
            assert_eq!(view.rows.len(), 2);
            assert_eq!(view.selected.as_deref(), Some(b.id.as_str()));
            assert_ne!(a.id, b.id);
            assert!(
                shelf(
                    service.clone(),
                    Some(selection::Choice::Save("missing-id".into())),
                    None
                )
                .await
                .is_err()
            );
            drop(service);
            let reopened = Arc::new(AppService::new(config).unwrap());
            assert_eq!(
                shelf(reopened, None, None).await.unwrap().selected,
                Some(b.id)
            );
        });
    }
}
