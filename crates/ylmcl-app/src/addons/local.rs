use super::{
    destination, error, invalid, material, LocalAddonSource, Material, Members, MAX_PATHS,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_contract::CommandError;
use ylmcl_orchestrator::zip::PackArchive;

const BUDGET: u64 = super::MAX_BYTES;

#[derive(Default)]
pub(super) struct Prepared {
    _scratch: Option<tempfile::TempDir>,
    pub(super) members: Members,
    pub(super) files: BTreeMap<Material, PathBuf>,
}

pub(super) fn prepare(source: Option<&LocalAddonSource>) -> Result<Prepared, CommandError> {
    let Some(source) = source else {
        return Ok(Prepared::default());
    };
    let input = &source.path;
    if !input.is_absolute() {
        return Err(invalid("请选择本机文件、目录或 ZIP。"));
    }
    let metadata = fs::symlink_metadata(input).map_err(error)?;
    if crate::player::is_link(&metadata) {
        return Err(invalid("不会跟随内容来源中的文件或目录链接。"));
    }
    let scratch = tempfile::tempdir().map_err(error)?;
    let mut content = Prepared::default();
    let mut bytes = 0_u64;
    let mut append =
        |path: &str, produce: &mut dyn FnMut(&Path, u64) -> Result<(), CommandError>| {
            let relative = destination(path)?;
            if content.members.len() >= MAX_PATHS || content.members.contains_key(&relative) {
                return Err(invalid("内容超过 5,000 项，或多个条目映射到了同一路径。"));
            }
            let part = scratch.path().join(content.members.len().to_string());
            produce(&part, BUDGET - bytes)?;
            let verified = material(&part)?;
            if verified.size > BUDGET - bytes {
                return Err(invalid("本次附加内容超过 1 GiB。"));
            }
            bytes += verified.size;
            content.members.insert(relative, verified.clone());
            content.files.entry(verified).or_insert(part);
            Ok(())
        };
    let target = source.target.trim();
    if metadata.is_dir() || source.unpack_zip {
        let prefix = if target.is_empty() {
            String::new()
        } else {
            destination(target)?
        };
        let map = |p: &str| {
            if prefix.is_empty() {
                p.to_owned()
            } else {
                format!("{prefix}/{p}")
            }
        };
        if metadata.is_dir() {
            let mut to_visit = vec![input.clone()];
            let mut visited = 0;
            while let Some(dir) = to_visit.pop() {
                for entry in fs::read_dir(dir).map_err(error)? {
                    let entry = entry.map_err(error)?;
                    visited += 1;
                    if visited > MAX_PATHS * 2 {
                        return Err(invalid("来源目录过大。"));
                    }
                    let path = entry.path();
                    let kind = fs::symlink_metadata(&path).map_err(error)?;
                    if crate::player::is_link(&kind) {
                        return Err(invalid("不会跟随内容来源中的文件或目录链接。"));
                    }
                    if kind.is_dir() {
                        to_visit.push(path);
                    } else if kind.is_file() {
                        let relative = path
                            .strip_prefix(input)
                            .map_err(error)?
                            .to_str()
                            .ok_or_else(|| invalid("来源路径不能表示为可移植文本。"))?
                            .replace('\\', "/");
                        append(&map(&relative), &mut |part, budget| {
                            copy(&path, part, budget)
                        })?;
                    } else {
                        return Err(invalid("来源包含不能复制的特殊文件。"));
                    }
                }
            }
        } else {
            let mut archive = PackArchive::open(input).map_err(error)?;
            let names: Vec<_> = archive
                .names()
                .filter(|n| !n.ends_with('/'))
                .take(MAX_PATHS + 1)
                .map(str::to_owned)
                .collect();
            if names.len() > MAX_PATHS {
                return Err(invalid("ZIP 中的内容超过 5,000 项。"));
            }
            for name in names {
                // Validate before concatenation. An invalid entry is not silently skipped.
                let entry = ylmcl_core::SafeRelativePath::parse(&name).map_err(error)?;
                append(&map(entry.as_str()), &mut |part, budget| {
                    archive.copy_member(&name, part, budget).map_err(error)
                })?;
            }
        }
    } else if metadata.is_file() {
        let name = if target.is_empty() {
            input
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| invalid("请填写目标文件名。"))?
        } else {
            target
        };
        append(name, &mut |part, budget| copy(input, part, budget))?;
    } else {
        return Err(invalid("请选择普通文件、目录或 ZIP。"));
    }
    if content.members.is_empty() {
        return Err(invalid("来源没有可安装的文件。"));
    }
    super::portable_slots(content.members.keys())?;
    content._scratch = Some(scratch);
    Ok(content)
}

fn copy(source: &Path, target: &Path, limit: u64) -> Result<(), CommandError> {
    let file = fs::File::open(source).map_err(error)?;
    if file.metadata().map_err(error)?.len() > limit {
        return Err(invalid("本次附加内容超过 1 GiB。"));
    }
    let mut file = file.take(limit + 1);
    let mut out = fs::File::create_new(target).map_err(error)?;
    if std::io::copy(&mut file, &mut out).map_err(error)? > limit {
        return Err(invalid("本次附加内容超过 1 GiB。"));
    }
    out.flush().map_err(error)
}
