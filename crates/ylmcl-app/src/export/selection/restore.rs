//! Recover only into a fresh directory. Never overlay a running instance or adopt launch settings.
use super::*;
use ylmcl_orchestrator::zip::VerifiedPackSource;
pub struct Restore {
    path: PathBuf,
    stamp: String,
    files: BTreeMap<String, String>,
    directories: Vec<String>,
    bytes: u64,
    legacy: bool,
}
impl Restore {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn legacy(&self) -> bool {
        self.legacy
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .chain(self.directories.iter())
            .map(String::as_str)
    }
    pub fn inspect(path: &Path) -> Result<Self> {
        if !plain(path)?.is_file() {
            return Err(bad("请选择资料 ZIP"));
        }
        let mut zip = PackArchive::open_fingerprinted(path).map_err(bad)?;
        if zip.has_duplicate_names() {
            return Err(bad("存在同名文件"));
        }
        let legacy = !zip.names().any(|n| n == MANIFEST);
        let header = if legacy {
            ylmcl_contract::EXPORT_MANIFEST_ENTRY
        } else {
            MANIFEST
        };
        let raw = zip.read(header, 16 * 1024 * 1024).map_err(bad)?;
        let manifest: serde_json::Value = serde_json::from_slice(&raw).map_err(bad)?;
        let mut extra = BTreeSet::new();
        if legacy {
            if manifest["format"] != header || manifest["schema_version"] != 1 {
                return Err(bad("不支持此版本 ZIP"));
            }
        } else {
            if manifest["format"] != "ylmcl-native-game-data" || manifest["version"] != 1 {
                return Err(bad("不支持此迁移包版本"));
            }
            if let Some(values) = manifest.get("explicit_additional_directories") {
                extra = extra_directories(
                    &serde_json::from_value::<Vec<String>>(values.clone()).map_err(bad)?,
                )?;
            }
        }
        let mut out = Self {
            path: path.into(),
            stamp: zip
                .source_sha1()
                .ok_or_else(|| bad("无法验证迁移包"))?
                .into(),
            files: BTreeMap::new(),
            directories: vec![],
            bytes: 0,
            legacy,
        };
        let mut seen = BTreeSet::new();
        for member in zip.names().filter(|n| *n != header) {
            let name = member.strip_suffix('/').unwrap_or(member);
            let top = name.split('/').next().unwrap_or_default();
            let lower = top.to_ascii_lowercase();
            let dir = member.ends_with('/');
            let allowed = if legacy {
                matches!(lower.as_str(), "mods" | "config") && (dir || name.contains('/'))
            } else {
                match root_kind(&lower) {
                    Some(is_dir) => is_dir == (dir || name.contains('/')),
                    None => extra.contains(top) && (dir || name.contains('/')),
                }
            };
            if !allowed
                || !valid(name)
                || name
                    .split('/')
                    .enumerate()
                    .any(|(i, n)| protected(n, i == 0))
                || !seen.insert(name.to_lowercase())
                || seen.len() >= MAX_ENTRIES
            {
                return Err(bad(format!("不支持或不安全的迁入路径：{member}")));
            }
            if dir {
                out.directories.push(name.into());
            } else {
                let size = zip.member_size(member).ok_or_else(|| bad("缺少文件大小"))?;
                out.bytes = out
                    .bytes
                    .checked_add(size)
                    .filter(|v| *v <= MAX_UNPACKED_BYTES)
                    .ok_or_else(|| bad("超过内置解包上限 16 GiB，请用 ZIP64 工具手动取回"))?;
                out.files.insert(name.into(), member.into());
            }
        }
        if seen.is_empty() {
            return Err(bad("没有可迁入的文件"));
        }
        Ok(out)
    }
    pub fn extract(&self, destination: &Path) -> Result<()> {
        if !destination.is_absolute() || destination.try_exists().map_err(bad)? {
            return Err(bad("请选择尚不存在的新目录"));
        }
        let parent = destination.parent().ok_or_else(|| bad("缺少目标目录"))?;
        let mut zip = VerifiedPackSource::open(&self.path, &self.stamp)
            .and_then(|s| s.into_archive())
            .map_err(bad)?;
        let temp = tempfile::tempdir_in(parent).map_err(bad)?;
        let mut remaining = self.bytes;
        zip.extract_selected(
            &self.files,
            temp.path(),
            &mut remaining,
            &BTreeSet::new(),
            &|| Ok(()),
        )
        .map_err(bad)?;
        if remaining != 0 {
            return Err(bad("解包大小与预览不符"));
        }
        for dir in &self.directories {
            fs::create_dir_all(temp.path().join(dir)).map_err(bad)?;
        }
        ylmcl_storage::atomic::rename_noclobber_blocking(temp.path(), destination).map_err(bad)?;
        let _ = temp.keep();
        Ok(())
    }
}
