//! Player-owned PNGs. A filename records the model, so opening the folder
//! or moving it to another computer does not require a database or an account.
use super::{
    online_target, storage_error, validate_skin_png, AppService, AppearanceTarget, CommandError,
    SkinModel, UpdateAppearanceRequest,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_storage::FileLease;

const FILE_LIMIT: u64 = 4 * 1024 * 1024;
pub const PAGE: usize = 8;

#[derive(Debug, Clone)]
pub struct SavedSkin {
    file: String,
    pub name: String,
    pub model: SkinModel,
    pub width: u32,
    pub height: u32,
    pub bytes: Arc<[u8]>,
    digest: [u8; 32],
}

impl SavedSkin {
    pub fn same_entry(&self, other: &Self) -> bool {
        self.file == other.file && self.digest == other.digest
    }
}

#[derive(Debug)]
pub struct Page {
    pub items: Vec<SavedSkin>,
    pub offset: usize,
    pub total: usize,
    pub unreadable: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    pub target: AppearanceTarget,
    pub name: String,
    uuid: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Local,
    Minecraft,
    LittleSkin,
}
impl Provider {
    pub fn upload(self) -> Option<&'static str> {
        match self {
            Self::Minecraft => Some("https://www.minecraft.net/msaprofile/mygames/editskin"),
            Self::LittleSkin => Some("https://littleskin.cn/skinlib/upload"),
            Self::Local => None,
        }
    }
}
impl Recipient {
    pub fn provider(&self) -> Provider {
        match &self.target {
            AppearanceTarget::Account(id) if id.starts_with("littleskin-") => Provider::LittleSkin,
            t if online_target(t) => Provider::Minecraft,
            _ => Provider::Local,
        }
    }
    pub fn same_player(&self, other: &Self) -> bool {
        self.provider() == other.provider() && self.uuid == other.uuid
    }
}
#[derive(Debug)]
pub enum Assignment {
    Local,
    Website { png: PathBuf, url: &'static str },
}

fn error(message: &str) -> CommandError {
    CommandError::invalid_argument(message)
}
fn folder(root: &Path, create: bool) -> Result<Option<PathBuf>, CommandError> {
    let mut dir = root.to_path_buf();
    for part in ["skins", "wardrobe"] {
        dir.push(part);
        if create {
            if let Err(e) = fs::create_dir(&dir) {
                if e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(storage_error(&dir, "create", e));
                }
            }
        }
        if ylmcl_storage::directory_identity(&dir)
            .map_err(|_| error("衣柜目录不可用或指向了其他位置。请检查文件夹。"))?
            .is_none()
        {
            return Ok(None);
        }
    }
    Ok(Some(dir))
}

fn normal(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
    }
    meta.is_file()
}

fn check_png(bytes: &[u8], model: SkinModel) -> Result<(u32, u32), CommandError> {
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(error("皮肤文件不能超过 4 MiB。"));
    }
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_limits(png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    let mut image = decoder
        .read_info()
        .map_err(|_| error("请使用完整的 PNG 皮肤文件。"))?;
    let (w, h) = image.info().size();
    if !(64..=1024).contains(&w)
        || w % 64 != 0
        || (h != w && h != w / 2)
        || image.info().animation_control.is_some()
    {
        return Err(error(
            "需要 64×64 或 64×32 的 PNG 皮肤，也可使用同比例的高清皮肤。",
        ));
    }
    if h != w && model == SkinModel::Slim {
        return Err(error("旧版皮肤只有经典模型。"));
    }
    let mut data = vec![0; image.output_buffer_size()];
    image
        .next_frame(&mut data)
        .map_err(|_| error("PNG 像素不完整，已保留原文件。"))?;
    image.finish().map_err(|_| error("PNG 末尾不完整。"))?;
    Ok((w, h))
}

fn read_file(path: &Path) -> Result<Vec<u8>, CommandError> {
    if !path
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("png"))
    {
        return Err(error("请选用 PNG 皮肤。"));
    }
    let info = fs::symlink_metadata(path).map_err(|e| storage_error(path, "inspect", e))?;
    if !normal(&info) || info.len() > FILE_LIMIT {
        return Err(error("请选择不超过 4 MiB 的本机 PNG 文件。"));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000).share_mode(1);
    }
    let handle = options
        .open(path)
        .map_err(|e| storage_error(path, "open", e))?;
    let opened = handle
        .metadata()
        .map_err(|e| storage_error(path, "inspect", e))?;
    if !normal(&opened) || opened.len() > FILE_LIMIT {
        return Err(error("文件已改变，请重新选择。"));
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    handle
        .take(FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| storage_error(path, "read", e))?;
    if bytes.len() as u64 != opened.len() {
        return Err(error("皮肤读取期间发生变化，请重试。"));
    }
    Ok(bytes)
}

fn parts(path: &Path) -> Result<(String, SkinModel), CommandError> {
    let stem = path
        .file_stem()
        .and_then(|v| v.to_str())
        .ok_or_else(|| error("请先为皮肤设置可读的文件名。"))?;
    Ok(if let Some(name) = stem.strip_suffix(" - slim") {
        (name.to_owned(), SkinModel::Slim)
    } else {
        (
            stem.strip_suffix(" - classic").unwrap_or(stem).to_owned(),
            SkinModel::Classic,
        )
    })
}

fn load(path: &Path) -> Result<SavedSkin, CommandError> {
    let (name, model) = parts(path)?;
    let bytes = read_file(path)?;
    let (width, height) = check_png(&bytes, model)?;
    Ok(SavedSkin {
        file: path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| error("皮肤文件名无效"))?
            .into(),
        name,
        model,
        width,
        height,
        digest: Sha256::digest(&bytes).into(),
        bytes: bytes.into(),
    })
}

impl AppService {
    /// Read an explicitly chosen source for a draft. No collection or account writes.
    pub fn skin_draft(path: &Path) -> Result<(String, SkinModel, Vec<u8>), CommandError> {
        let (name, model) = parts(path)?;
        let bytes = read_file(path)?;
        check_png(&bytes, model)?;
        Ok((name, model, bytes))
    }
    pub fn wardrobe_directory(&self) -> Result<PathBuf, CommandError> {
        folder(self.require_data_dir()?, true)?.ok_or_else(|| error("衣柜目录已被移动。"))
    }
    /// Decode at most one visible page, with limits enforced on each PNG.
    pub fn saved_skins(&self, offset: usize) -> Result<Page, CommandError> {
        let mut rows = vec![];
        let mut unreadable = 0;
        if let Some(dir) = folder(self.require_data_dir()?, false)? {
            for entry in fs::read_dir(&dir).map_err(|e| storage_error(&dir, "read", e))? {
                let Ok(e) = entry else {
                    unreadable += 1;
                    continue;
                };
                let path = e.path();
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                {
                    continue;
                }
                let Ok(meta) = e.metadata() else {
                    unreadable += 1;
                    continue;
                };
                if !normal(&meta) {
                    unreadable += 1;
                    continue;
                }
                rows.push((meta.modified().ok(), path));
            }
        }
        rows.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let total = rows.len();
        let offset = offset.min(total.saturating_sub(1)) / PAGE * PAGE;
        let items = rows
            .into_iter()
            .skip(offset)
            .take(PAGE)
            .filter_map(|(_, p)| match load(&p) {
                Ok(item) => Some(item),
                Err(_) => {
                    unreadable += 1;
                    None
                }
            })
            .collect();
        Ok(Page {
            items,
            offset,
            total,
            unreadable,
        })
    }

    /// Preserve original pixels and model, and never replace an existing PNG.
    pub fn save_skin(
        &self,
        label: &str,
        model: SkinModel,
        bytes: &[u8],
    ) -> Result<SavedSkin, CommandError> {
        check_png(bytes, model)?;
        if label.chars().any(char::is_control) {
            return Err(error("皮肤名称不能包含换行或控制字符。"));
        }
        let label = label.trim();
        if label.is_empty()
            || label.chars().count() > 48
            || label
                .chars()
                .any(|c| c.is_control() || r#"\/:"*?<>|"#.contains(c))
            || matches!(label, "." | "..")
        {
            return Err(error(
                "请用 1 到 48 个字为皮肤命名，不含文件夹分隔符或特殊符号。",
            ));
        }
        let kind = if model == SkinModel::Slim {
            "slim"
        } else {
            "classic"
        };
        let dir = self.wardrobe_directory()?;
        let _guard = FileLease::acquire_exclusive(&dir.join(".library.lock"))
            .map_err(|e| storage_error(&dir, "lock", e))?;
        for n in 1..=999 {
            let name = if n == 1 {
                label.to_owned()
            } else {
                format!("{label} ({n})")
            };
            let path = dir.join(format!("{name} - {kind}.png"));
            if path
                .try_exists()
                .map_err(|e| storage_error(&path, "inspect", e))?
            {
                if let Ok(old) = load(&path) {
                    if old.bytes.as_ref() == bytes {
                        return Ok(old);
                    }
                }
                continue;
            }
            let mut staging = tempfile::NamedTempFile::new_in(&dir)
                .map_err(|e| storage_error(&dir, "stage", e))?;
            staging
                .write_all(bytes)
                .and_then(|_| staging.as_file().sync_all())
                .map_err(|e| storage_error(&dir, "save", e))?;
            let handle = staging
                .persist_noclobber(&path)
                .map_err(|e| storage_error(&dir, "publish", e.error))?;
            drop(handle);
            return load(&path);
        }
        Err(error("同名皮肤过多，请换一个名称。"))
    }

    pub fn saved_skin_file(&self, skin: &SavedSkin) -> Result<PathBuf, CommandError> {
        let dir = folder(self.require_data_dir()?, false)?
            .ok_or_else(|| error("找不到衣柜，请刷新。"))?;
        let path = dir.join(&skin.file);
        let current = load(&path)?;
        if current.digest != skin.digest
            || current.width != skin.width
            || current.height != skin.height
            || current.model != skin.model
            || current.bytes != skin.bytes
        {
            return Err(error("皮肤已被更改，请刷新衣柜后再试。"));
        }
        Ok(path)
    }

    pub fn wardrobe_recipients(
        &self,
        fallback: Option<&AppearanceTarget>,
    ) -> Result<Vec<Recipient>, CommandError> {
        let mut people = self
            .accounts()?
            .accounts
            .into_iter()
            .map(|a| Recipient {
                target: AppearanceTarget::Account(a.account_id),
                name: a.player_name,
                uuid: a.player_uuid,
            })
            .collect::<Vec<_>>();
        if let Some(target) = fallback.filter(|k| !matches!(k, AppearanceTarget::Account(_))) {
            let (name, uuid) = self.appearance_identity(target)?;
            let local = Recipient {
                target: target.clone(),
                name,
                uuid,
            };
            people.insert(0, local);
        }
        Ok(people)
    }

    /// Bind to a saved artifact and a profile, never to "the active account".
    /// Online targets return only a local handoff. No authentication, upload
    /// or launcher-only override is performed here.
    pub fn assign_saved_skin(
        &self,
        skin: &SavedSkin,
        recipient: &Recipient,
    ) -> Result<Assignment, CommandError> {
        let path = self.saved_skin_file(skin)?;
        let _identity_lease = match &recipient.target {
            AppearanceTarget::Account(_) => Some(self.require_auth()?.wardrobe_lease()?),
            AppearanceTarget::Instance(id) => {
                Some(crate::version_settings::lock(self.require_data_dir()?, id)?)
            }
            AppearanceTarget::Offline => None,
        };
        let (name, uuid) = self.appearance_identity(&recipient.target)?;
        if name != recipient.name || uuid != recipient.uuid {
            return Err(error(
                "目标账号或角色已变化，未应用皮肤。请刷新后重新选择。",
            ));
        }
        if let Some(url) = recipient.provider().upload() {
            if recipient.provider() == Provider::Minecraft && skin.width != 64 {
                return Err(error(
                    "Minecraft 官网需要标准尺寸。请使用 64×64 或经典 64×32 皮肤。",
                ));
            }
            return Ok(Assignment::Website { png: path, url });
        }
        validate_skin_png(&skin.bytes, skin.model).map_err(|_| {
            error("本机离线身份需要 64×64 或经典 64×32 的 PNG，不超过 256 KiB。高清原图已保留。")
        })?;
        let current = self.local_appearance(recipient.target.clone(), false)?;
        if current.png.as_deref() != Some(skin.bytes.as_ref()) || current.model != skin.model {
            let actual = self.update_local_appearance(
                UpdateAppearanceRequest {
                    target: recipient.target.clone(),
                    model: skin.model,
                    png: Some(skin.bytes.to_vec()),
                },
                false,
            )?;
            if actual.model != skin.model || actual.png.as_deref() != Some(skin.bytes.as_ref()) {
                return Err(error("保存后皮肤已改变，请刷新当前外观核对。"));
            }
        }
        Ok(Assignment::Local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::{AccountSummary, AccountTargetRequest};
    fn image(height: u32, byte: u8) -> Vec<u8> {
        let mut bytes = vec![];
        let mut encoder = png::Encoder::new(&mut bytes, 64, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![byte; 64 * height as usize * 4])
            .unwrap();
        writer.finish().unwrap();
        bytes
    }
    fn app(path: &Path) -> AppService {
        AppService::new(crate::AppConfig {
            data_dir: Some(path.to_owned()),
            ..Default::default()
        })
        .unwrap()
    }
    #[test]
    fn saved_png_roundtrips_outside_the_launcher_and_never_clobbers_a_name() {
        let parent = tempfile::tempdir().unwrap();
        let svc = app(parent.path());
        assert!(svc.saved_skins(0).unwrap().items.is_empty());
        assert!(!parent.path().join("skins/wardrobe").exists());
        let a = image(64, 19);
        let b = image(64, 90);
        let first = svc.save_skin("霜月", SkinModel::Slim, &a).unwrap();
        let same = svc.save_skin("霜月", SkinModel::Slim, &a).unwrap();
        let second = svc.save_skin("霜月", SkinModel::Slim, &b).unwrap();
        assert_eq!(first.file, same.file);
        assert_ne!(first.file, second.file);
        let original = svc.saved_skin_file(&first).unwrap();
        assert_eq!(fs::read(&original).unwrap(), a);
        let portable = tempfile::tempdir().unwrap();
        let fresh = app(portable.path());
        let imported = fresh.wardrobe_directory().unwrap().join(&first.file);
        fs::copy(&original, &imported).unwrap();
        let picture = fresh.saved_skins(0).unwrap().items.pop().unwrap();
        assert_eq!(picture.model, SkinModel::Slim);
        assert_eq!(picture.bytes.as_ref(), &a);
        fs::write(&original, &b).unwrap();
        assert!(svc.saved_skin_file(&first).is_err());
        assert_eq!(fs::read(&original).unwrap(), b);
        fs::write(&original, b"unreadable").unwrap();
        let r = svc.saved_skins(0).unwrap();
        assert_eq!((r.items.len(), r.unreadable), (1, 1));
        assert_eq!(fs::read(&original).unwrap(), b"unreadable");
    }

    #[test]
    fn choosing_another_offline_profile_does_not_switch_login_or_preview() {
        let tmp = tempfile::tempdir().unwrap();
        let svc = app(tmp.path());
        svc.create_offline_account("Birch").unwrap();
        let selected = svc
            .create_offline_account("Hazel")
            .unwrap()
            .selected_account_id;
        let list = svc.wardrobe_recipients(None).unwrap();
        let who = list.iter().find(|u| u.name == "Birch").unwrap();
        let other = list.iter().find(|u| u.name == "Hazel").unwrap();
        let saved = svc
            .save_skin("林间", SkinModel::Slim, &image(64, 99))
            .unwrap();
        assert!(matches!(
            svc.assign_saved_skin(&saved, who).unwrap(),
            Assignment::Local
        ));
        let reopened = app(tmp.path());
        let new = reopened.appearance(who.target.clone()).unwrap();
        assert_eq!(new.model, SkinModel::Slim);
        assert_eq!(new.png.as_deref(), Some(saved.bytes.as_ref()));
        assert_eq!(
            reopened
                .local_appearance(who.target.clone(), true)
                .unwrap()
                .png,
            None
        );
        assert_eq!(reopened.appearance(other.target.clone()).unwrap().png, None);
        assert_eq!(reopened.accounts().unwrap().selected_account_id, selected);
        let AppearanceTarget::Account(id) = &who.target else {
            unreachable!()
        };
        reopened
            .remove_account(&AccountTargetRequest {
                account_id: id.clone(),
            })
            .unwrap();
        assert!(reopened.assign_saved_skin(&saved, who).is_err());
        assert_eq!(
            fs::read(reopened.saved_skin_file(&saved).unwrap()).unwrap(),
            saved.bytes.as_ref()
        );
    }

    #[test]
    fn website_handoffs_are_bound_to_provider_player_and_png_without_remote_calls() {
        let tmp = tempfile::tempdir().unwrap();
        let svc = app(tmp.path());
        svc.create_offline_account("Active").unwrap();
        let store = crate::accounts::AccountsStore::new(&tmp.path().join("auth"));
        let uuid = "123456781234123412341234567890ab";
        for prefix in ["msa", "littleskin"] {
            store
                .upsert(&AccountSummary {
                    account_id: format!("{prefix}-{uuid}"),
                    player_name: "Juniper".into(),
                    player_uuid: uuid.into(),
                    needs_reauth: true,
                })
                .unwrap();
        }
        let original = svc.accounts().unwrap().selected_account_id;
        let card = svc
            .save_skin("Sun", SkinModel::Classic, &image(64, 88))
            .unwrap();
        let people = svc.wardrobe_recipients(None).unwrap();
        for provider in [Provider::Minecraft, Provider::LittleSkin] {
            let recipient = people.iter().find(|p| p.provider() == provider).unwrap();
            let Assignment::Website { png, url } = svc.assign_saved_skin(&card, recipient).unwrap()
            else {
                panic!()
            };
            assert_eq!(Some(url), provider.upload());
            assert_eq!(fs::read(png).unwrap(), card.bytes.as_ref());
            assert_eq!(
                svc.local_appearance(recipient.target.clone(), true)
                    .unwrap()
                    .png,
                None
            );
            assert_eq!(svc.accounts().unwrap().selected_account_id, original);
            let AppearanceTarget::Account(id) = &recipient.target else {
                unreachable!()
            };
            store
                .upsert(&AccountSummary {
                    account_id: id.clone(),
                    player_name: "Renamed".into(),
                    player_uuid: uuid.into(),
                    needs_reauth: true,
                })
                .unwrap();
            assert!(svc.assign_saved_skin(&card, recipient).is_err());
        }
    }

    #[test]
    fn invalid_paths_truncated_pixels_and_bad_models_stay_out_of_the_collection() {
        let tmp = tempfile::tempdir().unwrap();
        let svc = app(tmp.path());
        let legacy = image(32, 17);
        for name in ["", "..", "../escape", r"a\b", "C:skin", "!\n"] {
            assert!(svc.save_skin(name, SkinModel::Classic, &legacy).is_err())
        }
        assert!(svc.save_skin("test", SkinModel::Slim, &legacy).is_err());
        assert!(svc
            .save_skin("test", SkinModel::Classic, &legacy[..33])
            .is_err());
        assert!(svc
            .save_skin("test", SkinModel::Classic, &image(63, 0))
            .is_err());
        assert!(svc.save_skin("test", SkinModel::Classic, &legacy).is_ok());
    }
}
