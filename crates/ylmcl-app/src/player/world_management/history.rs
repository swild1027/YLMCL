//! Publish one verified world into a candidate. Full exports retain archive sidecars.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
use ylmcl_history::{uid, Catalog, Evidence, Origin, Point, Record, Store};
type Outcome<T> = std::result::Result<T, String>;
use ylmcl_history::inventory as describe;
fn verify(path: &Path, record: &Record) -> Outcome<()> {
    if describe(path)? != (record.digest.clone(), record.files, record.logical) {
        return Err("世界文件清单或 SHA-256 与取点不符".into());
    }
    if path
        .join("session.lock")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("历史包含不应恢复的世界锁".into());
    }
    match &record.evidence {
        Evidence::OfflineWorldV1 => {
            probe::level(path)?;
        }
        Evidence::ArchiveV1(v) => {
            if v.roots.is_empty() {
                return Err("归档没有世界".into());
            }
            for root in &v.roots {
                if !root.is_empty() {
                    ylmcl_core::SafeRelativePath::parse(root).map_err(|e| e.to_string())?;
                }
                probe::level(&path.join(root))?;
            }
        }
    }
    writable_files(path)
}

fn writable_files(#[cfg_attr(not(windows), allow(unused_variables))] path: &Path) -> Outcome<()> {
    // Only touch unpublished independent files, never source or repository attributes.
    #[cfg(windows)]
    {
        let mut pending = vec![path.to_owned()];
        while let Some(dir) = pending.pop() {
            for child in fs::read_dir(dir).map_err(|e| e.to_string())? {
                let child = child.map_err(|e| e.to_string())?;
                let meta = fs::symlink_metadata(child.path()).map_err(|e| e.to_string())?;
                if is_link(&meta) {
                    return Err("恢复目录不能含链接".into());
                }
                if meta.is_dir() {
                    pending.push(child.path())
                } else if meta.permissions().readonly() {
                    let mut permissions = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    fs::set_permissions(child.path(), permissions).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}
fn separate(repo: &Path, dir: &Path) -> Outcome<()> {
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    if root.starts_with(repo) || repo.starts_with(root) {
        return Err("备份库必须位于启动器资料和游戏目录以外".into());
    }
    Ok(())
}
/// A review is bound to the registered game and its actual writable path.
/// A later change of selection must not redirect a restore.
#[derive(Clone, Debug)]
pub struct RecoveryTarget {
    game: ReviewedGame,
    new_root: Option<PathBuf>,
}

impl RecoveryTarget {
    pub fn game(&self) -> &InstanceSummary {
        &self.game.row
    }
    pub fn destination(&self) -> PathBuf {
        self.new_root
            .clone()
            .unwrap_or_else(|| self.game.writable.join("saves"))
    }
    /// No I/O here. Validate the exact folder component used at commit time
    /// before showing a player where their save would go.
    pub fn preview_path(&self, name: &str) -> Outcome<PathBuf> {
        if name.trim().is_empty() {
            return Err("请填写新名称。".into());
        }
        if self.creates_game() {
            return Ok(self.destination());
        }
        let folder =
            leaf(name).map_err(|_| "只填一个新文件夹名，不要输入路径或特殊字符。".to_owned())?;
        Ok(self.destination().join(folder))
    }
    pub fn creates_game(&self) -> bool {
        self.new_root.is_some()
    }
    fn validate(&self, app: &AppService) -> Outcome<instances::LoadedInstance> {
        let base = self.game.reload(app).map_err(|e| e.message)?;
        if let Some(reviewed) = &self.new_root {
            let current = crate::storage_center::active(
                app.require_data_dir().map_err(|e| e.message)?,
                crate::storage_center::Area::Instances,
            )
            .map_err(|e| e.message)?;
            if reviewed != &current {
                return Err("新游戏的保存位置已改变，请重新选择目标。".into());
            }
        }
        Ok(base)
    }
}

impl AppService {
    pub fn history_preferences(&self) -> Outcome<PathBuf> {
        Ok(self
            .require_data_dir()
            .map_err(|e| e.message)?
            .join("history-sources"))
    }
    pub fn history_path(&self, path: &Path, new: bool) -> Outcome<PathBuf> {
        if !path.is_absolute() {
            return Err("请选择绝对路径".into());
        }
        let mut repo = path
            .parent()
            .ok_or("缺少父目录")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        repo.push(path.file_name().ok_or("缺少仓库名")?);
        if !new {
            normal(&repo).map_err(|e| e.message)?;
            // The original registry may be missing or unreadable. Opening an
            // existing vault must not enumerate unrelated game installations.
            return repo.canonicalize().map_err(|e| e.to_string());
        }
        let data = self.require_data_dir().map_err(|e| e.message)?;
        if data.exists() {
            separate(&repo, data)?;
        }
        crate::storage_center::check_new_history(data, &repo).map_err(|e| e.message)?;
        // Visibility is a browsing preference, not a change in ownership.
        for i in instances::load_registry(data)
            .map_err(|e| e.message)?
            .instances
        {
            if i.game_dir().exists() {
                separate(&repo, &i.game_dir())?;
            }
        }
        Ok(repo)
    }
    pub fn capture_history(
        &self,
        store: &Store,
        id: &str,
        name: &str,
        note: &str,
        prior: Option<&Point>,
    ) -> Outcome<Catalog> {
        self.capture_bound_history(store, id, name, note, prior, None)
            .map(|(catalog, _)| catalog)
    }

    /// Pin the exact selection shown on the save screen and return the event
    /// that was published. Source timestamps are not a reliable event ID.
    pub fn backup_selected_world(
        &self,
        store: &Store,
        id: &str,
        world: &World,
        note: &str,
        prior: Option<&Point>,
    ) -> Outcome<(Catalog, String)> {
        self.capture_bound_history(store, id, &world.folder, note, prior, Some(world))
    }

    fn capture_bound_history(
        &self,
        store: &Store,
        id: &str,
        name: &str,
        note: &str,
        prior: Option<&Point>,
        shown: Option<&World>,
    ) -> Outcome<(Catalog, String)> {
        if note.chars().count() > 120 || note.chars().any(char::is_control) {
            return Err("备注请使用不超过 120 个字符的单行文字".into());
        }
        let instance = ordinary(self, id).map_err(|e| e.message)?;
        let _guard = self.stopped(&instance).map_err(|e| e.message)?;
        let dir = folder(self, id, name).map_err(|e| e.message)?;
        separate(store.path(), &instance.game_dir())?;
        if dir.join(".git").try_exists().map_err(|e| e.to_string())? {
            return Err(
                "这个世界已用 Git 管理。请到「其他工具的备份」中选择 Git，直接查看已有记录。"
                    .into(),
            );
        }
        let _world = world_lock(&dir).map_err(|e| e.message)?;
        let level = probe::level(&dir)?;
        if let Some(saved) = shown {
            let old = saved.level.as_ref().map_err(|_| "无法读取所选存档。")?;
            if saved.path != dir
                || old.name != level.name
                || old.last_played != level.last_played
                || old.data_version != level.data_version
            {
                return Err("存档位置或内容已经改变，请刷新世界列表后再备份。".into());
            }
        }
        let (world_id, copy_id, parent) = if let Some(p) = prior {
            store.confirm(p)?;
            if matches!(&p.record.evidence, Evidence::ArchiveV1(v) if v.roots.len()!=1) {
                return Err("不能将单个世界接续到多世界归档".into());
            }
            let old = &p.record;
            let same = old.origin.instance == id && old.origin.folder == name;
            (
                old.origin.world_id.clone(),
                if same {
                    old.origin.copy_id.clone()
                } else {
                    uid()?
                },
                Some(old.event.clone()),
            )
        } else {
            (uid()?, uid()?, None)
        };
        let origin = Origin {
            instance: id.into(),
            instance_name: instance.display_name().to_owned(),
            folder: name.into(),
            title: level.name,
            components: crate::environment::profile(&instance).components,
            last_played: level.last_played,
            world_id,
            copy_id,
            parent,
        };
        let captured_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis() as u64;
        let (digest, files, logical) = describe(&dir)?;
        let record = Record {
            event: uid()?,
            origin,
            note: note.trim().into(),
            captured_ms,
            digest,
            files,
            logical,
            evidence: Evidence::OfflineWorldV1,
        };
        store.capture(&dir, record.clone(), || {
            if describe(&dir)?.0 != record.digest {
                return Err("备份期间存档发生了变化，这次没有保存备份。".into());
            }
            Ok(())
        })?;
        let catalog = store
            .catalog()
            .map_err(|why| format!("备份已写入，但读取列表失败。请重新打开备份库核对。{why}"))?;
        Ok((catalog, record.event))
    }
    pub fn extract_history(&self, store: &Store, point: &Point, target: &Path) -> Outcome<PathBuf> {
        if !target.is_absolute() || target.try_exists().map_err(|e| e.to_string())? {
            return Err("请选择尚不存在的新目录".into());
        }
        let parent = target
            .parent()
            .ok_or("缺少父目录")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if parent.starts_with(store.path()) {
            return Err("请在仓库外恢复".into());
        }
        let stage = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let world = stage.path().join("world");
        store.restore(point, &world)?;
        verify(&world, &point.record)?;
        rename_noclobber_blocking(&world, target).map_err(|e| e.to_string())?;
        Ok(target.into())
    }
    pub fn recover_history(
        &self,
        store: &Store,
        point: &Point,
        target: &str,
        name: &str,
        playable: bool,
    ) -> Outcome<Published> {
        let reviewed = self.review_recovery_target(target, playable)?;
        self.restore_reviewed_world(store, point, &reviewed, name)
    }
    pub fn review_recovery_target(&self, target: &str, playable: bool) -> Outcome<RecoveryTarget> {
        let base = ordinary(self, target).map_err(|e| e.message)?;
        if base.is_local()
            && crate::game_files::GameDirs::for_instance(&base)
                .map_err(|e| e.message)?
                .shared
        {
            return Err(
                "这个游戏目录由多个版本共用。请选择存档独立的游戏，或把备份提取到文件夹。".into(),
            );
        }
        if playable && !base.is_installed() {
            return Err("请先安装用来创建副本的游戏。".into());
        }
        let game = ReviewedGame::read(&base).map_err(|e| e.message)?;
        let new_root = if playable {
            Some(
                crate::storage_center::active(
                    self.require_data_dir().map_err(|e| e.message)?,
                    crate::storage_center::Area::Instances,
                )
                .map_err(|e| e.message)?,
            )
        } else {
            None
        };
        Ok(RecoveryTarget { game, new_root })
    }
    pub fn restore_reviewed_world(
        &self,
        store: &Store,
        point: &Point,
        reviewed: &RecoveryTarget,
        name: &str,
    ) -> Outcome<Published> {
        reviewed.preview_path(name)?;
        if matches!(&point.record.evidence,Evidence::ArchiveV1(a) if a.roots.len()!=1) {
            return Err("请先将整份备份提取到新文件夹，再选择要导入的世界。".into());
        }
        let base = reviewed.validate(self)?;
        let target = &reviewed.game.row.id;
        let playable = reviewed.creates_game();
        let data = self.require_data_dir().map_err(|e| e.message)?;
        let _guard = self.stopped(&base).map_err(|e| e.message)?;
        let root = reviewed.game.writable.clone();
        separate(store.path(), &root)?;
        let parent = if let Some(p) = &reviewed.new_root {
            let p = p.clone();
            fs::create_dir_all(&p).map_err(|e| e.to_string())?;
            no_overlap(&base.game_dir(), &p).map_err(|e| e.message)?;
            separate(store.path(), &p)?;
            p
        } else {
            root.clone()
        };
        let stage = tempfile::tempdir_in(if playable {
            parent.parent().unwrap_or(data)
        } else {
            &root
        })
        .map_err(|e| e.to_string())?;
        let (world, dest, id) = if playable {
            if !base.is_installed() {
                return Err("请先安装选中的游戏。".into());
            }
            no_overlap(&base.game_dir(), data).map_err(|e| e.message)?;
            let (dst, version) =
                stage_environment(&base, &root, stage.path()).map_err(|e| e.message)?;

            let id = instances::new_instance_id(&parent);
            instances::independent_document(
                &base,
                stage.path(),
                &id,
                &version,
                Some((name, &base.document.identity)),
            )
            .map_err(|e| e.message)?;
            let saves = dst.join("saves");
            fs::create_dir(&saves).map_err(|e| e.to_string())?;
            (
                saves.join(leaf(&point.record.origin.folder).map_err(|e| e.message)?),
                parent.join(&id),
                id,
            )
        } else {
            let saves = reviewed.game.saves().map_err(|e| e.message)?;
            let dest = new_world(&saves, name).map_err(|e| e.message)?;
            (stage.path().join("world"), dest, target.clone())
        };
        let root = match &point.record.evidence {
            Evidence::OfflineWorldV1 => "",
            Evidence::ArchiveV1(v) if v.roots.len() == 1 => v.roots[0].as_str(),
            Evidence::ArchiveV1(_) => return Err("多世界包请先完整取回到独立目录".into()),
        };
        if root.is_empty() {
            store.restore(point, &world)?;
            verify(&world, &point.record)?;
        } else {
            store.restore_archive_world(point, &world)?;
            probe::level(&world)?;
            writable_files(&world)?;
        }
        reviewed.validate(self)?;
        if playable {
            publish(stage, &dest).map_err(|e| e.message)?;
        } else {
            let saves = reviewed.game.saves().map_err(|e| e.message)?;
            fs::create_dir_all(&saves).map_err(|e| e.to_string())?;
            normal(&saves).map_err(|e| e.message)?;
            rename_noclobber_blocking(&world, &dest).map_err(|e| e.to_string())?;
        }
        Ok(Published {
            instance_id: id,
            path: if playable { dest.join("game") } else { dest },
            created: playable,
        })
    }
}
