//! A row id names a logical slot. A click belongs to the particular file
//! shown there. These observations stay in the open view, never in a recipe.
use super::*;
use crate::game_files::GameDirs;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use ylmcl_storage::jar_index::JarObservation;

/// A dropped JAR is executable input. Compare the actual staged bytes with
/// the preview, even when a replacement has the same name and length.
pub struct ModImportPreview {
    path: PathBuf,
    file: JarObservation,
    sha256: String,
}

impl ModImportPreview {
    pub fn read(path: PathBuf) -> Result<Self, CommandError> {
        if path
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("jar"))
        {
            return Err(invalid_argument("请选择 .jar 格式的模组文件。"));
        }
        let file = JarObservation::read(&path).ok_or_else(Self::changed)?;
        Self::read_observed(path, file)
    }

    pub(crate) fn read_observed(path: PathBuf, file: JarObservation) -> Result<Self, CommandError> {
        let (_, sha256) = CheckedFile::open(&path)
            .and_then(|mut source| source.digest())
            .map_err(|e| storage_error(&path, "核对", e))?;
        if !file.still_matches(&path) {
            return Err(Self::changed());
        }
        Ok(Self { path, file, sha256 })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn size_bytes(&self) -> u64 {
        self.file.size_bytes()
    }

    pub(crate) fn unchanged(&self) -> bool {
        self.file.still_matches(&self.path)
    }

    fn changed() -> CommandError {
        invalid_argument("无法确认拖入的文件仍是原件，未添加。请核对后重新拖入。")
    }

    pub(crate) fn copy_checked(
        &self,
        path: &Path,
        output: &mut fs::File,
    ) -> Result<(), CommandError> {
        use std::io::Write;
        if self.path != path || !self.file.still_matches(path) {
            return Err(Self::changed());
        }
        let (_, sha256) = CheckedFile::open(path)
            .and_then(|mut source| source.digest_observing(|chunk| output.write_all(chunk)))
            .map_err(|e| storage_error(path, "复制文件到", e))?;
        if self.sha256 != sha256 || !self.file.still_matches(path) {
            return Err(Self::changed());
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) file: JarObservation,
    enabled: bool,
    receipt: Option<[u8; 32]>,
}

fn receipt_key(row: Option<&ResourceReceipt>) -> Option<[u8; 32]> {
    // Retain no second copy of a potentially large dependency list.
    row.map(|r| Sha256::digest(serde_json::to_vec(r).expect("serializable receipt")).into())
}

impl Seen {
    pub(super) fn new(
        file: JarObservation,
        enabled: bool,
        receipt: Option<&ResourceReceipt>,
    ) -> Self {
        Self {
            file,
            enabled,
            receipt: receipt_key(receipt),
        }
    }
}

/// Additional vetoes for the native Mod desk. They confer no permission
/// to write. The engine independently resolves the layout and the slot.
pub struct ModReview {
    pub(super) instance_id: String,
    pub(super) mods: PathBuf,
    pub(super) directory: Option<Identity>,
    parent: Option<Identity>,
    pub(super) rows: HashMap<String, Seen>,
}

fn directory(path: &Path) -> Result<Option<Identity>, CommandError> {
    ylmcl_storage::directory_identity(path).map_err(|e| storage_error(path, "检查模组文件夹", e))
}

impl ModReview {
    pub fn row_ids(&self) -> impl Iterator<Item = &str> {
        self.rows.keys().map(String::as_str)
    }
    pub(super) fn begin(id: &str, dirs: &GameDirs) -> Result<Self, CommandError> {
        let mods = dirs.writable.join("mods");
        Ok(Self {
            instance_id: id.into(),
            directory: directory(&mods)?,
            parent: directory(&dirs.writable)?,
            mods,
            rows: HashMap::new(),
        })
    }

    pub(super) fn check_directory(&self, mods: &Path) -> Result<(), CommandError> {
        if self.mods != mods
            || self.directory != directory(mods)?
            || self.parent != directory(self.mods.parent().expect("mods directory"))?
        {
            return Err(invalid_argument("模组目录已更换，请刷新后重新选择。"));
        }
        Ok(())
    }

    pub(super) fn check_created_directory(&self, id: Identity) -> Result<(), CommandError> {
        if self.directory.is_some_and(|seen| seen != id)
            || (self.parent.is_some()
                && self.parent != directory(self.mods.parent().expect("mods directory"))?)
        {
            return Err(invalid_argument("模组目录已更换，请刷新后重新选择。"));
        }
        Ok(())
    }

    pub(super) fn check_row(
        &self,
        row: &str,
        path: &Path,
        enabled: bool,
        receipt: Option<&ResourceReceipt>,
    ) -> Result<&JarObservation, CommandError> {
        let seen = self
            .rows
            .get(row)
            .ok_or_else(|| invalid_argument("无法核对列表中的模组文件，请刷新后重新选择。"))?;
        if seen.enabled != enabled
            || seen.receipt != receipt_key(receipt)
            || !seen.file.still_matches(path)
        {
            return Err(invalid_argument(
                "文件、启停状态或安装记录已变化，请核对后重新选择。",
            ));
        }
        Ok(&seen.file)
    }

    /// Retain a selection across a refresh only if both observations exist.
    pub fn same_row(&self, next: &Self, row: &str) -> bool {
        self.instance_id == next.instance_id
            && self.mods == next.mods
            && self.directory == next.directory
            && self.parent == next.parent
            && self
                .rows
                .get(row)
                .is_some_and(|seen| next.rows.get(row) == Some(seen))
    }
}

impl AppService {
    pub fn review_mod_inventory(
        &self,
        id: &str,
    ) -> Result<(ModInventory, ModReview), CommandError> {
        let dirs = GameDirs::load(self.require_data_dir()?, id)?;
        let mut review = ModReview::begin(id, &dirs)?;
        let inventory = self.inventory_in_dirs(id, dirs, Some(&mut review))?;
        review.check_directory(&inventory.listing.mods_dir)?;
        Ok((inventory, review))
    }

    pub fn reviewed_mod_remove_preview(
        &self,
        review: &ModReview,
        row_id: &str,
    ) -> Result<LocalModRemovePreview, CommandError> {
        let data = self.require_data_dir()?;
        let dirs = GameDirs::load(data, &review.instance_id)?;
        dirs.require_isolation()?;
        review.check_directory(&dirs.checked_path(Path::new("mods"))?)?;
        let observed = inspect_mod_removal(data, &review.instance_id, row_id, &dirs)?;
        let path = &observed.preview.disk_path;
        review.check_row(
            row_id,
            path,
            *path == dirs.root.join(&observed.relative_path),
            observed.receipt.as_ref(),
        )?;
        require_mod_identity(path, observed.identity)?;
        Ok(observed.preview)
    }

    /// Re-resolve just one row, without parsing every JAR to check a dialog.
    /// Download publication still verifies the confirmed release and bytes.
    pub fn reviewed_mod_location(
        &self,
        review: &ModReview,
        row_id: Option<&str>,
    ) -> Result<PathBuf, CommandError> {
        let data = self.require_data_dir()?;
        let dirs = GameDirs::load(data, &review.instance_id)?;
        review.check_directory(&dirs.checked_path(Path::new("mods"))?)?;
        let Some(row_id) = row_id else {
            return review
                .directory
                .map(|_| review.mods.clone())
                .ok_or_else(|| invalid_argument("此游戏还没有模组文件夹。"));
        };
        let (name, path, enabled) = toggle_slot(&dirs.root, &dirs.writable, row_id)?;
        let relative = relative_path(&dirs.root, &dirs.writable, &name);
        let receipt = unique_mod_receipt(data, &review.instance_id, &dirs.root, &relative)?;
        review.check_row(row_id, &path, enabled, receipt.as_ref())?;
        Ok(path)
    }
}
