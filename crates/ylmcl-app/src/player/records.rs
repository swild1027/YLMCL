use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ylmcl_contract::VersionSettingsOverrides;

const IMAGE_LIMIT: u64 = 12 << 20;
const PREFS: &[&str] = &[
    "java",
    "memory",
    "gc",
    "smart_tuning",
    "process_priority",
    "jvm_arguments",
    "game_arguments",
    "java_compat_warning",
    "pre_launch_file_check",
];
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Captured {
    Runtime(BTreeMap<String, Value>),
    Visual(Option<Vec<u8>>),
    Mod {
        file: String,
        sha1: String,
        enabled: bool,
    },
}
#[derive(Serialize, Deserialize)]
struct Edit {
    id: String,
    target: EnvironmentTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<ylmcl_storage::deployment::Identity>,
    before: Captured,
    after: Option<Captured>,
    mods_before: BTreeMap<String, String>,
    world_before: Option<String>,
    changed_mods: bool,
    undone: bool,
}
fn file_owner(
    dirs: &crate::resource_install::ResourceDirs,
    target: &EnvironmentTarget,
) -> Result<Option<ylmcl_storage::deployment::Identity>> {
    if *target == EnvironmentTarget::RuntimeSettings {
        return Ok(None);
    }
    crate::resource_install::ensure_writable(dirs)?;
    let owner = ylmcl_storage::directory_identity(&dirs.writable)
        .map_err(error)?
        .ok_or_else(|| invalid("无法确认游戏目录，请核对游戏位置。"))?;
    Ok(Some(owner))
}

impl Edit {
    fn check_directory(&self, dirs: &crate::resource_install::ResourceDirs) -> Result<()> {
        if self.directory != file_owner(dirs, &self.target)? {
            return Err(invalid(
                "无法确认这是记录改动时的游戏目录，未修改文件。请核对游戏位置和版本隔离设置。",
            ));
        }
        Ok(())
    }
}

fn runtime_prefs(s: &VersionSettingsOverrides) -> Result<BTreeMap<String, Value>> {
    let json = serde_json::to_value(s).map_err(error)?;
    Ok(PREFS
        .iter()
        .map(|k| (k.to_string(), json.get(k).cloned().unwrap_or(Value::Null)))
        .collect())
}
fn visual_path(writable: &Path, target: &EnvironmentTarget) -> Result<PathBuf> {
    let rel = match target {
        EnvironmentTarget::IrisSelection => "config/iris.properties",
        EnvironmentTarget::OptifineSelection => "optionsshaders.txt",
        _ => return Err(invalid("不是光影配置")),
    };
    checked_under(writable, Path::new(rel))
}
fn capture(
    i: &instances::LoadedInstance,
    writable: &Path,
    target: &EnvironmentTarget,
) -> Result<Captured> {
    if *target == EnvironmentTarget::RuntimeSettings {
        return Ok(Captured::Runtime(runtime_prefs(&i.document.settings)?));
    }
    if let EnvironmentTarget::ModEnabled { row_id } = target {
        let (file, path, enabled) = crate::mods::toggle_slot(&i.game_dir(), writable, row_id)?;
        let p = checked_under(writable, path.strip_prefix(writable).map_err(error)?)?;
        return Ok(Captured::Mod {
            file,
            sha1: ylmcl_storage::sha1_file_blocking(&p).map_err(error)?,
            enabled,
        });
    }
    let p = visual_path(writable, target)?;
    Ok(Captured::Visual(if p.try_exists().map_err(error)? {
        Some(bounded(&p, 1 << 20)?)
    } else {
        None
    }))
}
fn saved_worlds(writable: &Path) -> Result<String> {
    let dir = checked_under(writable, Path::new("saves"))?;
    if !dir.try_exists().map_err(error)? {
        return Ok("no-saves".into());
    }
    let mut locks = Vec::new();
    for row in fs::read_dir(&dir).map_err(error)? {
        let row = row.map_err(error)?;
        if row.file_type().map_err(error)?.is_dir() {
            locks.push(super::experiments::world_lock(&row.path())?);
        }
    }
    super::experiments::world_stamp(&dir)
}
fn mods(writable: &Path, except: &Captured) -> Result<BTreeMap<String, String>> {
    let dir = checked_under(writable, Path::new("mods"))?;
    let mut found = BTreeMap::new();
    if dir.try_exists().map_err(error)? {
        for row in fs::read_dir(dir).map_err(error)? {
            let row = row.map_err(error)?;
            let name = row
                .file_name()
                .into_string()
                .map_err(|_| invalid("非文本 Mod 文件名。"))?;
            if matches!(except,Captured::Mod{file,..} if file==&name) {
                continue;
            }
            if name.to_lowercase().ends_with(".jar") {
                let p = checked_under(writable, &Path::new("mods").join(&name))?;
                found.insert(name, ylmcl_storage::sha1_file_blocking(&p).map_err(error)?);
            }
        }
    }
    Ok(found)
}
impl AppService {
    pub(super) fn pin_moment(
        &self,
        instance: &str,
        id: String,
        note: String,
        picture: Option<&Path>,
    ) -> Result<Moment> {
        let dir = self.player_dir(instance, "moments")?;
        let path = item_path(&dir, &id)?;
        if note.chars().count() > 2048 || (note.trim().is_empty() && picture.is_none()) {
            return Err(invalid("时刻需要一句便签或一张截图。"));
        }
        let image_digest = if let Some(p) = picture {
            let bytes = bounded(p, IMAGE_LIMIT)?;
            let mut png = png::Decoder::new(std::io::Cursor::new(&bytes))
                .read_info()
                .map_err(error)?;
            if u64::from(png.info().width) * u64::from(png.info().height) > 32_000_000
                || png.output_buffer_size() > 128 << 20
            {
                return Err(invalid("截图像素过多。"));
            }
            png.next_frame(&mut vec![0; png.output_buffer_size()])
                .map_err(error)?;
            let digest = ylmcl_storage::sha1_hex(&bytes);
            ylmcl_storage::write_atomic_blocking(
                self.player_dir(instance, "images")?.join(&digest),
                &bytes,
            )
            .map_err(error)?;
            Some(digest)
        } else {
            None
        };
        let value = Moment {
            id,
            instance_id: instance.into(),
            created_ms: now(),
            note,
            image_digest,
        };
        match insert(&path, &value) {
            Ok(()) => Ok(value),
            Err(e) if path.is_file() => {
                let old: Moment = read_json(&path)?;
                if old.note == value.note && old.image_digest == value.image_digest {
                    Ok(old)
                } else {
                    Err(e)
                }
            }
            Err(e) => Err(e),
        }
    }
    pub fn moment_image(&self, instance: &str, id: &str) -> Result<Vec<u8>> {
        let m: Moment = read_json(&item_path(&self.player_dir(instance, "moments")?, id)?)?;
        let hash = m.image_digest.ok_or_else(|| invalid("时刻没有照片。"))?;
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("照片标识损坏。"));
        }
        let bytes = bounded(
            &self.player_dir(instance, "images")?.join(&hash),
            IMAGE_LIMIT,
        )?;
        if ylmcl_storage::sha1_hex(&bytes) != hash {
            return Err(invalid("照片字节与记录不符。"));
        }
        Ok(bytes)
    }
    pub(super) fn edit_ids(&self, instance: &str) -> Result<Vec<String>> {
        Ok(list::<Edit>(&self.player_dir(instance, "environment")?)?
            .into_iter()
            .map(|e| e.id)
            .collect())
    }
    pub(super) fn begin_edit(
        &self,
        instance: &str,
        id: &str,
        target: EnvironmentTarget,
    ) -> Result<EnvironmentResult> {
        let path = item_path(&self.player_dir(instance, "environment")?, id)?;
        let _lock = ylmcl_storage::FileLease::acquire_exclusive(&path.with_extension("lock"))
            .map_err(error)?;
        if path.is_file() {
            let old: Edit = read_json(&path)?;
            if old.target != target {
                return Err(invalid("这次编辑编号已绑定另一种环境设置。"));
            }
            return Ok(EnvironmentResult {
                id: id.into(),
                target,
                state: if old.undone {
                    "undone"
                } else if old.after.is_some() {
                    "sealed"
                } else {
                    "recording"
                }
                .into(),
                changed: vec![],
            });
        }
        let data = self.require_data_dir()?;
        let i = instances::load(data, instance)?;
        let _guard = self.stopped(&i)?;
        let _settings = crate::version_settings::lock(data, instance)?;
        let i = instances::load(data, instance)?;
        let dirs = crate::resource_install::resource_root(data, instance)?;
        let directory = file_owner(&dirs, &target)?;
        let before = capture(&i, &dirs.writable, &target)?;
        let world_before = matches!(target, EnvironmentTarget::ModEnabled { .. })
            .then(|| saved_worlds(&dirs.writable))
            .transpose()?;
        let edit = Edit {
            directory,
            id: id.into(),
            mods_before: mods(&dirs.writable, &before)?,
            world_before,
            before,
            target: target.clone(),
            after: None,
            changed_mods: false,
            undone: false,
        };
        insert(&path, &edit)?;
        Ok(EnvironmentResult {
            id: id.into(),
            target,
            state: "recording".into(),
            changed: vec![],
        })
    }
    pub(super) fn environment_edit(
        &self,
        instance: &str,
        id: &str,
        seal: bool,
        apply: bool,
    ) -> Result<EnvironmentResult> {
        let data = self.require_data_dir()?;
        let path = item_path(&self.player_dir(instance, "environment")?, id)?;
        let _lock = ylmcl_storage::FileLease::acquire_exclusive(&path.with_extension("lock"))
            .map_err(error)?;
        let mut edit: Edit = read_json(&path)?;
        let i = instances::load(data, instance)?;
        let _guard = self.stopped(&i)?;
        let dirs = crate::resource_install::resource_root(data, instance)?;
        if edit.id != id {
            return Err(invalid("环境记录与选中的改动不一致。"));
        }
        edit.check_directory(&dirs)?;
        let current = capture(&i, &dirs.writable, &edit.target)?;
        let current_mods = mods(&dirs.writable, &edit.before)?;
        let world_drift = if let Some(stamp) = &edit.world_before {
            saved_worlds(&dirs.writable)? != *stamp
        } else {
            false
        };
        edit.check_directory(&dirs)?;
        if seal && edit.after.is_none() {
            edit.after = Some(current.clone());
            edit.changed_mods = current_mods != edit.mods_before;
            save(&path, &edit)?;
        }
        let after = edit
            .after
            .as_ref()
            .ok_or_else(|| invalid("尚未记录改动后的环境。"))?;
        let mut changed = Vec::new();
        let mut conflict = false;
        let mut at_before = true;
        match (&edit.before, after, &current) {
            (Captured::Runtime(before), Captured::Runtime(after), Captured::Runtime(current)) => {
                for k in PREFS
                    .iter()
                    .copied()
                    .filter(|k| before.get(*k) != after.get(*k))
                {
                    changed.push(k.to_string());
                    conflict |= current.get(k) != after.get(k) && current.get(k) != before.get(k);
                    at_before &= current.get(k) == before.get(k);
                }
            }
            (
                Captured::Mod {
                    sha1: old,
                    enabled: before,
                    ..
                },
                Captured::Mod {
                    sha1: new,
                    enabled: after,
                    ..
                },
                Captured::Mod {
                    sha1: actual,
                    enabled: now,
                    ..
                },
            ) => {
                conflict = old != new || actual != new;
                at_before = now == before;
                if before != after {
                    changed.push("mod_enabled".into());
                }
            }
            (Captured::Visual(_), Captured::Visual(_), Captured::Visual(_)) => {
                if after != &edit.before {
                    changed.push("shader_selection_file".into());
                }
                at_before = current == edit.before;
                conflict = !at_before && current != *after;
            }
            _ => return Err(invalid("环境记录类型不一致。")),
        }
        let state = if edit.undone {
            "undone"
        } else if edit.changed_mods || current_mods != edit.mods_before || world_drift {
            "trial_required"
        } else if conflict {
            "conflict"
        } else if changed.is_empty() {
            "unchanged"
        } else if !apply {
            if at_before {
                "already_restored"
            } else {
                "ready"
            }
        } else {
            if !at_before {
                match (&edit.before, after) {
                    (Captured::Runtime(before), Captured::Runtime(after)) => {
                        self.try_change_version_settings(instance, |s| {
                            let mut json = serde_json::to_value(&*s).map_err(error)?;
                            for k in &changed {
                                let value = json.get(k).unwrap_or(&Value::Null);
                                if value != &before[k] && value != &after[k] {
                                    return Err(invalid("设置在预览之后改变了。"));
                                }
                                if before[k].is_null() {
                                    json.as_object_mut().unwrap().remove(k);
                                } else {
                                    json[k] = before[k].clone();
                                }
                            }
                            *s = serde_json::from_value(json).map_err(error)?;
                            Ok(())
                        })?;
                    }
                    (Captured::Mod { enabled, .. }, _) => {
                        let EnvironmentTarget::ModEnabled { row_id } = &edit.target else {
                            unreachable!()
                        };
                        self.set_local_mod_enabled_locked(
                            ylmcl_contract::SetLocalModEnabledRequest {
                                instance_id: instance.into(),
                                row_id: row_id.clone(),
                                enabled: *enabled,
                            },
                            &_guard,
                        )?;
                    }
                    (Captured::Visual(bytes), _) => {
                        crate::resource_install::ensure_writable(&dirs)?;
                        if capture(&i, &dirs.writable, &edit.target)? != *after {
                            return Err(invalid("光影设置在预览之后改变了。"));
                        }
                        let current_dirs = crate::resource_install::resource_root(data, instance)?;
                        edit.check_directory(&current_dirs)?;
                        let p = visual_path(&current_dirs.writable, &edit.target)?;
                        if let Some(bytes) = bytes {
                            ylmcl_storage::write_atomic_blocking(&p, bytes).map_err(error)?;
                        } else {
                            fs::remove_file(p).map_err(error)?;
                        }
                    }
                    _ => unreachable!(),
                }
            }
            edit.undone = true;
            save(&path, &edit)?;
            "undone"
        };
        Ok(EnvironmentResult {
            id: id.into(),
            target: edit.target,
            state: state.into(),
            changed,
        })
    }
}
