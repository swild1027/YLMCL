use super::*;
#[derive(Default)]
pub struct Discovery {
    pub items: Vec<Reference>,
    pub signals: Vec<String>,
}
const FOLDERS: &[&str] = &[
    "backups",
    "backup",
    "ftbbackups",
    "ftbbackups2",
    "ftbbackups3",
    "simplebackups",
    "aromabackup",
    "advancedbackups",
    "textile_backup",
    "drivebackupv2",
    "ebackup",
    "serverbackup",
    "advancedserverbackup",
    "minebackup",
    "autobackup",
    "simplebackup",
    "paperbackup",
    "zipbackup",
    "worldbackup",
    "worlds",
    "zips",
    "snapshots",
    "incremental",
    "incrementals",
    "differential",
    "differentials",
    "archives",
];
const COMPONENTS: &[(&str, &str)] = &[
    ("ftbbackups3", "FTB Backups 3"),
    ("ftbbackups2", "FTB Backups 2"),
    ("ftbbackups", "FTB Backups"),
    ("aromabackup", "AromaBackup"),
    ("simplebackups", "Simple Backups"),
    ("simplebackup", "Simple Backup"),
    ("advancedbackups", "Advanced Backups"),
    ("textilebackup", "Textile Backup"),
    ("serverutilities", "ServerUtilities"),
    ("fastback", "FastBack"),
    ("chronos", "Chronos"),
    ("drivebackupv2", "DriveBackupV2"),
    ("ebackup", "eBackup"),
    ("serverbackup", "Server Backup"),
    ("paperbackup", "PaperBackup"),
    ("autobackup", "AutoBackup"),
    ("worldbackup", "WorldBackup"),
];
fn component(s: &str) -> Option<&'static str> {
    let key = s.to_ascii_lowercase().replace(['-', '_', ' '], "");
    COMPONENTS
        .iter()
        .find(|(prefix, _)| key.starts_with(prefix))
        .map(|(_, name)| *name)
}
fn chain(p: &Path) -> Option<String> {
    let n = p.file_name()?.to_string_lossy().to_ascii_lowercase();
    if n.contains("incomplete")
        || n.ends_with(".tmp")
        || n.ends_with(".part")
        || n.ends_with(".partial")
    {
        return Some("尚未完成的归档".into());
    }
    if n.contains("-partial")
        || n.contains("incremental")
        || n.contains("differential")
        || n.ends_with(".ab")
        || p.ancestors().skip(1).take(4).any(|part| {
            part.file_name().is_some_and(|v| {
                matches!(
                    v.to_string_lossy().to_ascii_lowercase().as_str(),
                    "incremental" | "incrementals" | "differential" | "differentials"
                )
            }) && !n.ends_with("-full.zip")
                && !n.ends_with("-full")
        })
    {
        return Some("差异或增量链，需要原工具还原完整状态".into());
    }
    None
}
impl Reference {
    pub fn archive(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err("请选择绝对路径".into());
        }
        let m = plain(path)?;
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("无法识别文件名")?
            .to_owned();
        let n = label.to_ascii_lowercase();
        let mut blocked = chain(path);
        let (kind, hint) = if m.is_dir() {
            if path.join(".git").exists()
                || path.join("objects").is_dir() && path.join("HEAD").exists()
                || path.join("snapshots").is_dir() && path.join("keys").is_dir()
            {
                blocked = Some("请从 Git 或 Restic 入口原位打开".into());
            }
            (Kind::Folder, "目录 · 请先确认是静止备份")
        } else if n.ends_with(".zip") {
            (Kind::Zip, "ZIP · 待核对")
        } else if [
            ".tar", ".tar.gz", ".tgz", ".tar.zst", ".tar.lz4", ".tar.bz2",
        ]
        .iter()
        .any(|s| n.ends_with(s))
        {
            (Kind::Tar, "TAR · 收录需临时展开")
        } else {
            blocked = Some(blocked.unwrap_or_else(|| "未知或专用格式，请先用原工具恢复".into()));
            (Kind::Zip, "其他归档")
        };
        Ok(Self {
            location: Location::External {
                provider: hint.into(),
                reference: path.display().to_string(),
            },
            label,
            hint: hint.into(),
            kind,
            blocked,
            path: path.into(),
        })
    }
}
fn components(root: &Path, signals: &mut Vec<String>) -> Result<()> {
    for dir in ["mods", "plugins", "config", "serverutilities"] {
        let p = root.join(dir);
        if !plain(&p).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(p).map_err(err)?.take(5000) {
            let e = entry.map_err(err)?;
            let n = e.file_name().to_string_lossy().into_owned();
            if let Some(tag) = component(&n) {
                if n.ends_with(".jar") || n.ends_with(".jar.disabled") {
                    signals.push(format!("{tag} 组件文件 · {n}"))
                } else if n.ends_with(".cfg")
                    || n.ends_with(".json")
                    || n.ends_with(".json5")
                    || n.ends_with(".toml")
                {
                    signals.push(format!("{tag} 配置 · {n}"));
                    if let Ok(file) = archive::open(&e.path()) {
                        let mut data = String::new();
                        if file.take(262144).read_to_string(&mut data).is_ok() {
                            for line in data.lines().map(str::trim).filter(|l| {
                                l.starts_with("B:enable_backups=")
                                    || l.starts_with("B:only_backup_claimed_chunks=")
                                    || l.starts_with("B:prefer_speed_over_backup_consistency=")
                            }) {
                                signals.push(line.chars().take(100).collect());
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
/// Explicitly selected collection. A plain child with level.dat may itself be a backup.
pub fn discover(root: &Path) -> Result<Discovery> {
    search(root, true)
}
/// Never suggest live save directories as completed backup folders.
pub fn discover_environment(root: &Path) -> Result<Discovery> {
    search(root, false)
}
fn search(root: &Path, collection: bool) -> Result<Discovery> {
    if !root.is_absolute() || !plain(root)?.is_dir() {
        return Err("请选择游戏、服务端或备份目录".into());
    }
    let mut d = Discovery::default();
    components(root, &mut d.signals)?;
    let mut stack = vec![(root.to_owned(), 0, false)];
    let mut budget = 10000;
    while let Some((p, depth, inside)) = stack.pop() {
        if !plain(&p)?.is_dir() {
            continue;
        }
        if p.join(".git").exists() || p.join("HEAD").exists() && p.join("objects").exists() {
            d.signals
                .push(format!("Git · {} · 请用 Git 入口打开", p.display()));
            continue;
        }
        if p.join("config").is_file() && p.join("snapshots").is_dir() && p.join("keys").is_dir() {
            d.signals.push(format!("Restic 候选 · {}", p.display()));
            continue;
        }
        if inside
            && ["backups.json", "backups.json5"].iter().any(|index| {
                p.parent()
                    .is_some_and(|parent| parent.join(index).is_file())
            })
            && !FOLDERS.iter().any(|s| p.ends_with(s))
        {
            // Keep indexed file-copy backups together, including siblings of the save.
            d.items.push(Reference::archive(&p)?);
            continue;
        }
        if (inside || collection) && p.join("level.dat").is_file() {
            d.items.push(Reference::archive(&p)?);
            continue;
        }
        for item in fs::read_dir(&p).map_err(err)? {
            if budget == 0 {
                d.signals
                    .push("达到 10000 项上限，请选择更具体的目录".into());
                stack.clear();
                break;
            }
            budget -= 1;
            let file = item.map_err(err)?.path();
            let n = file
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase();
            if n.starts_with('.') {
                continue;
            }
            let Ok(meta) = plain(&file) else { continue };
            if meta.is_dir() {
                let folder = FOLDERS.contains(&n.as_str());
                let game_saves = p.ends_with("saves");
                let chain_folder = matches!(
                    n.as_str(),
                    "incremental" | "incrementals" | "differential" | "differentials"
                );
                if (inside || folder) && !chain_folder && chain(&file).is_some() {
                    d.items.push(Reference::archive(&file)?);
                    continue;
                }
                if depth < 5
                    && (inside
                        || folder
                        || game_saves
                        || depth == 0 && matches!(n.as_str(), "saves" | "plugins")
                        || p.ends_with("plugins") && component(&n).is_some())
                {
                    if game_saves && !file.join(".git").exists() {
                        continue;
                    }
                    stack.push((file, depth + 1, inside || folder))
                } else if depth == 0 && file.join(".git").exists() {
                    d.signals
                        .push(format!("Git · {} · 请用 Git 入口打开", file.display()));
                } else if collection && depth == 0 && file.join("level.dat").is_file() {
                    d.items.push(Reference::archive(&file)?);
                }
            } else if [
                ".zip",
                ".tar",
                ".tar.gz",
                ".tar.zst",
                ".tgz",
                ".tar.bz2",
                ".tar.xz",
                ".tar.lz4",
                ".sbk",
                ".7z",
                ".ab",
                ".zip.tmp",
                ".zip.part",
            ]
            .iter()
            .any(|s| n.ends_with(s))
            {
                d.items.push(Reference::archive(&file)?);
            } else if matches!(
                n.as_str(),
                "backups.json5" | "backups.json" | "manifest.json"
            ) {
                d.signals.push(format!("发现索引 {}", file.display()))
            }
        }
    }
    d.items.sort_by(|a, b| b.path.cmp(&a.path));
    Ok(d)
}
