use super::*;

const MAX_SCAN_ENTRIES: usize = 16_384;
const MAX_DEPTH: usize = 32;

fn link_or_reparse(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

fn images_in(folder: &Path, remaining: usize) -> Result<Vec<PathBuf>, String> {
    let root = fs::symlink_metadata(folder).map_err(|e| format!("无法读取所选文件夹：{e}"))?;
    if !root.is_dir() || link_or_reparse(&root) {
        return Err("请选择本机的普通文件夹，不跟随链接或重解析目录。".into());
    }
    let mut pending = vec![(folder.to_owned(), 0)];
    let mut paths = Vec::new();
    let mut entries = 0;
    while let Some((dir, depth)) = pending.pop() {
        for entry in fs::read_dir(dir).map_err(|e| format!("无法枚举所选文件夹：{e}"))? {
            entries += 1;
            if entries > MAX_SCAN_ENTRIES {
                return Err("所选文件夹项目过多，请选一个更具体的图片目录。".into());
            }
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if link_or_reparse(&meta) {
                continue;
            }
            if meta.is_dir() {
                if depth == MAX_DEPTH {
                    return Err("所选文件夹嵌套过深，请选择下一级目录。".into());
                }
                pending.push((path, depth + 1));
            } else if meta.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ["png", "jpeg", "jpg", "webp"]
                            .iter()
                            .any(|k| k.eq_ignore_ascii_case(ext))
                    })
            {
                if paths.len() == remaining {
                    return Err("这个文件夹的图片超过图库剩余名额，请缩小选择范围。".into());
                }
                paths.push(path);
            }
        }
    }
    if paths.is_empty() {
        return Err("所选文件夹没有可导入的 PNG、JPEG 或 WebP 图片。".into());
    }
    paths.sort_unstable();
    Ok(paths)
}

pub(in crate::home_scene) fn collect_folder(
    root: &Path,
    expected: Config,
    folder: &Path,
) -> Result<Config, String> {
    let paths = images_in(folder, MAX_IMAGES - expected.assets.len())?;
    collect(root, expected, &paths)
}

fn current(root: &Path, expected: &Config) -> Result<Config, String> {
    let cfg = read(root)?;
    if &cfg != expected {
        return Err("首页图片库已在其他窗口改变。请重新读取后再操作。".into());
    }
    Ok(cfg)
}

fn discard_copy(root: &Path, asset: &Asset) -> Option<String> {
    let path = photo_path(root, asset.copy_id());
    match fs::remove_file(path) {
        Ok(()) => None,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => Some(format!("图库已更新，但旧本地副本未能清理：{e}")),
    }
}

pub(in crate::home_scene) fn remove(
    root: &Path,
    expected: &Config,
    id: &str,
) -> Result<(Config, Option<String>), String> {
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut cfg = current(root, expected)?;
    let index = cfg
        .assets
        .iter()
        .position(|p| p.id == id)
        .ok_or("这张图片已经不在图库。")?;
    let old = cfg.assets.remove(index);
    if cfg.active.as_deref() == Some(id) {
        cfg.active = None;
        cfg.framing = Framing::default();
    }
    if cfg.assets.is_empty() {
        cfg.rotate = false;
    }
    save(&dir, &cfg)?;
    Ok((cfg, discard_copy(root, &old)))
}

pub(in crate::home_scene) fn relink(
    root: &Path,
    expected: &Config,
    id: &str,
    path: &Path,
) -> Result<(Config, Photo, Option<String>), String> {
    let name = path
        .file_name()
        .ok_or("请选择替换图片。")?
        .to_string_lossy()
        .into_owned();
    if !valid_name(&name) {
        return Err("图片文件名无效。".into());
    }
    let bytes = raster(path)?;
    let pixels = decode(&bytes)?;
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut cfg = current(root, expected)?;
    let entry = cfg
        .assets
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("这张图片已经不在图库。")?;
    let old = entry.clone();
    // The entry keeps its identity. Publish new bytes under a new name so a
    // failed manifest write can never damage the old link.
    entry.name = name;
    entry.copy = Some(uuid::Uuid::new_v4().simple().to_string());
    let asset = entry.clone();
    let new = photo_path(root, asset.copy_id());
    let parent = new.parent().expect("profile-owned image folder");
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(&bytes)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist_noclobber(&new).map_err(|e| e.to_string())?;
    if let Err(error) = save(&dir, &cfg) {
        return Err(match fs::remove_file(new) {
            Ok(()) => error,
            Err(e) => format!("{error}；未能清理本次生成的副本：{e}"),
        });
    }
    Ok((cfg, prepared(asset, pixels, None), discard_copy(root, &old)))
}

pub(in crate::home_scene) fn set_rotation(
    root: &Path,
    expected: &Config,
    rotate: bool,
) -> Result<Config, String> {
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut cfg = current(root, expected)?;
    if rotate && cfg.assets.len() < 2 {
        return Err("至少需要两张图片才能轮换。".into());
    }
    cfg.rotate = rotate;
    save(&dir, &cfg)?;
    Ok(cfg)
}
